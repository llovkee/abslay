use std::collections::BTreeSet;

use syn::visit::{self, Visit};
use syn::{
    Attribute, ExprBlock, ExprClosure, ExprForLoop, ExprIf, ExprLoop, ExprMatch, ExprPath,
    ExprUnsafe, ExprWhile, File, ImplItemFn, Item, ItemExternCrate, ItemFn, ItemForeignMod,
    ItemImpl, ItemMacro, ItemMod, ItemStatic, ItemTrait, ItemUse, Macro, Signature,
    StaticMutability, TypePath, UseTree,
};

use crate::contracts::{
    ContractManifest, Diagnostic, DiagnosticLevel, EngineError, HYGIENE_MOD_PREFIX,
    ImplementationPatch, ResourceLimits, UnitContract,
};

const FORBIDDEN_MACROS: &[&str] = &[
    "todo",
    "unimplemented",
    "unreachable",
    "panic",
    "dbg",
    "include",
    "include_str",
    "include_bytes",
    "env",
    "option_env",
];

const FORBIDDEN_PATH_PREFIXES: &[&str] = &[
    "std::fs",
    "std::net",
    "std::process",
    "std::env",
    "std::os",
    "std::ffi",
    "std::thread",
    "core::ffi",
];

fn diag(code: &str, message: impl Into<String>) -> Diagnostic {
    Diagnostic {
        level: DiagnosticLevel::Error,
        code: code.to_string(),
        message: message.into(),
        span_line: None,
    }
}

pub fn validate_patch_ast(
    patch_json_bytes: &[u8],
    unit: &UnitContract,
    limits: &ResourceLimits,
) -> Result<ImplementationPatch, Vec<Diagnostic>> {
    if patch_json_bytes.len() > limits.max_patch_bytes.get() {
        return Err(vec![diag(
            "E_PATCH_SIZE",
            format!(
                "patch payload {} bytes exceeds limit {}",
                patch_json_bytes.len(),
                limits.max_patch_bytes.get()
            ),
        )]);
    }

    let patch: ImplementationPatch = serde_json::from_slice(patch_json_bytes)
        .map_err(|e| vec![diag("E_PATCH_JSON", format!("malformed patch JSON: {e}"))])?;

    let mut errors = Vec::new();
    if patch.unit_id != unit.unit_id {
        errors.push(diag(
            "E_UNIT_MISMATCH",
            format!(
                "patch unit_id '{}' does not match '{}'",
                patch.unit_id.as_str(),
                unit.unit_id.as_str()
            ),
        ));
    }

    let allowed: BTreeSet<&str> = unit.allowed_imports.iter().map(String::as_str).collect();
    validate_import_list(&patch.imports, &allowed, &mut errors);

    let mut synthetic = String::new();
    for helper in &patch.helper_functions {
        synthetic.push_str(helper);
        synthetic.push('\n');
    }
    synthetic.push_str("fn __abslay_exec() {\n");
    synthetic.push_str(&patch.function_body_rust);
    synthetic.push_str("\n}\n");

    let file = match syn::parse_file(&synthetic) {
        Ok(f) => f,
        Err(e) => {
            errors.push(diag("E_PATCH_SYNTAX", format!("Rust syntax error: {e}")));
            return Err(errors);
        }
    };

    validate_items(&file.items, unit, &allowed, &mut errors);

    if errors.is_empty() {
        Ok(patch)
    } else {
        Err(errors)
    }
}

pub fn validate_hygiene_modules(
    source: &str,
    manifest: &ContractManifest,
) -> Result<(), EngineError> {
    let file: File = syn::parse_file(source)
        .map_err(|e| EngineError::ProjectionIntegrity(format!("parse error: {e}")))?;

    for item in &file.items {
        let Item::Mod(item_mod) = item else {
            continue;
        };
        let mod_name = item_mod.ident.to_string();
        let Some(unit_name) = mod_name.strip_prefix(HYGIENE_MOD_PREFIX) else {
            continue;
        };
        let Some(unit) = manifest
            .units
            .iter()
            .find(|u| u.unit_id.as_str() == unit_name)
        else {
            return Err(EngineError::ProjectionIntegrity(format!(
                "undeclared hygiene module '{mod_name}'"
            )));
        };
        let Some((_, mod_items)) = &item_mod.content else {
            return Err(EngineError::ProjectionIntegrity(format!(
                "out-of-line hygiene module '{mod_name}' is forbidden"
            )));
        };
        let allowed: BTreeSet<&str> = unit.allowed_imports.iter().map(String::as_str).collect();
        let mut errors = Vec::new();
        validate_module_attrs(&item_mod.attrs, &allowed, &mut errors);
        validate_items(mod_items, unit, &allowed, &mut errors);
        if !errors.is_empty() {
            return Err(EngineError::HygieneGuardViolation(errors));
        }
    }
    Ok(())
}

fn validate_import_list(
    imports: &[String],
    allowed: &BTreeSet<&str>,
    errors: &mut Vec<Diagnostic>,
) {
    for raw in imports {
        let normalized = raw.trim().trim_start_matches("::");
        if normalized.contains('*') {
            errors.push(diag(
                "E_WILDCARD_IMPORT",
                format!("wildcard import '{raw}'"),
            ));
            continue;
        }
        if is_forbidden_path(normalized) {
            errors.push(diag(
                "E_FORBIDDEN_PATH",
                format!("forbidden import '{raw}'"),
            ));
        }
        if !allowed.contains(normalized) {
            errors.push(diag(
                "E_DISALLOWED_IMPORT",
                format!("import '{raw}' is not in allowed_imports"),
            ));
        }
    }
}

fn validate_module_attrs(
    attrs: &[Attribute],
    allowed: &BTreeSet<&str>,
    errors: &mut Vec<Diagnostic>,
) {
    let mut visitor = GuardVisitor {
        allowed,
        errors,
        max_lines: u8::MAX,
        current_depth: 0,
        max_depth: 0,
    };
    for attr in attrs {
        visitor.visit_attribute(attr);
    }
}

fn validate_items(
    items: &[Item],
    unit: &UnitContract,
    allowed: &BTreeSet<&str>,
    errors: &mut Vec<Diagnostic>,
) {
    let mut visitor = GuardVisitor {
        allowed,
        errors,
        max_lines: unit.complexity_limits.max_lines.get(),
        current_depth: 0,
        max_depth: 0,
    };
    for item in items {
        visitor.visit_item(item);
    }
    let limit = usize::from(unit.complexity_limits.max_nesting_depth.get());
    if visitor.max_depth > limit {
        visitor.errors.push(diag(
            "E_MAX_NESTING",
            format!("nesting depth {} exceeds limit {limit}", visitor.max_depth),
        ));
    }
}

fn check_function_lines(func: &ItemFn, max_lines: u8, errors: &mut Vec<Diagnostic>) {
    let wrapper = File {
        shebang: None,
        frontmatter: None,
        attrs: Vec::new(),
        items: vec![Item::Fn(func.clone())],
    };
    let formatted = prettyplease::unparse(&wrapper);
    let non_empty_lines = formatted
        .lines()
        .filter(|line| !line.trim().is_empty())
        .count();
    let body_lines = non_empty_lines.saturating_sub(2);
    if body_lines > usize::from(max_lines) {
        errors.push(diag(
            "E_MAX_LINES",
            format!(
                "function '{}' has {body_lines} formatted body lines (limit {max_lines})",
                func.sig.ident
            ),
        ));
    }
}

fn is_forbidden_path(path: &str) -> bool {
    let norm = path.trim_start_matches("::");
    FORBIDDEN_PATH_PREFIXES
        .iter()
        .any(|prefix| norm == *prefix || norm.starts_with(&format!("{prefix}::")))
}

fn normalize_syn_path(path: &syn::Path) -> String {
    path.segments
        .iter()
        .map(|s| s.ident.to_string())
        .collect::<Vec<_>>()
        .join("::")
}

fn collect_use_paths(tree: &UseTree, prefix: &str, out: &mut Vec<(String, bool)>) {
    match tree {
        UseTree::Path(p) => {
            let next = if prefix.is_empty() {
                p.ident.to_string()
            } else {
                format!("{prefix}::{}", p.ident)
            };
            collect_use_paths(&p.tree, &next, out);
        }
        UseTree::Name(n) => {
            let full = if prefix.is_empty() {
                n.ident.to_string()
            } else {
                format!("{prefix}::{}", n.ident)
            };
            out.push((full, false));
        }
        UseTree::Rename(r) => {
            let full = if prefix.is_empty() {
                r.ident.to_string()
            } else {
                format!("{prefix}::{}", r.ident)
            };
            out.push((full, false));
        }
        UseTree::Glob(_) => {
            out.push((format!("{prefix}::*"), true));
        }
        UseTree::Group(g) => {
            for sub in &g.items {
                collect_use_paths(sub, prefix, out);
            }
        }
    }
}

struct GuardVisitor<'a> {
    allowed: &'a BTreeSet<&'a str>,
    errors: &'a mut Vec<Diagnostic>,
    max_lines: u8,
    current_depth: usize,
    max_depth: usize,
}

impl<'a> GuardVisitor<'a> {
    fn enter_nested<F: FnOnce(&mut Self)>(&mut self, f: F) {
        self.current_depth = self.current_depth.saturating_add(1);
        if self.current_depth > self.max_depth {
            self.max_depth = self.current_depth;
        }
        f(self);
        self.current_depth = self.current_depth.saturating_sub(1);
    }

    fn check_path_str(&mut self, norm: &str, enforce_allowlist: bool) {
        if is_forbidden_path(norm) {
            self.errors
                .push(diag("E_FORBIDDEN_PATH", format!("forbidden path '{norm}'")));
            return;
        }
        if !enforce_allowlist || !norm.contains("::") {
            return;
        }
        let first = norm.split("::").next().unwrap_or("");
        let local_or_prelude = matches!(
            first,
            "self"
                | "super"
                | "crate"
                | "Self"
                | "Option"
                | "Result"
                | "Vec"
                | "String"
                | "Box"
                | "u8"
                | "u16"
                | "u32"
                | "u64"
                | "u128"
                | "usize"
                | "i8"
                | "i16"
                | "i32"
                | "i64"
                | "i128"
                | "isize"
                | "f32"
                | "f64"
                | "bool"
                | "char"
        );
        if local_or_prelude {
            return;
        }
        if !self.allowed.contains(norm) {
            self.errors.push(diag(
                "E_DISALLOWED_IMPORT",
                format!("external path '{norm}' is not in allowed_imports"),
            ));
        }
    }
}

impl<'ast> Visit<'ast> for GuardVisitor<'_> {
    fn visit_attribute(&mut self, attr: &'ast Attribute) {
        let name = normalize_syn_path(attr.path());
        if name == "allow" || name == "expect" {
            self.errors.push(diag(
                "E_LINT_SUPPRESSION",
                format!("attribute '#[{name}(...)]' is forbidden"),
            ));
        } else if name == "cfg_attr" {
            let tokens = quote::quote!(#attr).to_string();
            if tokens.contains("allow") || tokens.contains("expect") {
                self.errors.push(diag(
                    "E_LINT_SUPPRESSION",
                    "cfg_attr targeting allow/expect is forbidden",
                ));
            }
        }
        visit::visit_attribute(self, attr);
    }

    fn visit_expr_unsafe(&mut self, node: &'ast ExprUnsafe) {
        self.errors
            .push(diag("E_UNSAFE", "unsafe block is forbidden"));
        visit::visit_expr_unsafe(self, node);
    }

    fn visit_signature(&mut self, node: &'ast Signature) {
        if matches!(node.safety, syn::Safety::Unsafe(_)) {
            self.errors
                .push(diag("E_UNSAFE", "unsafe function signature is forbidden"));
        }
        visit::visit_signature(self, node);
    }

    fn visit_item_fn(&mut self, node: &'ast ItemFn) {
        check_function_lines(node, self.max_lines, self.errors);
        visit::visit_item_fn(self, node);
    }

    fn visit_impl_item_fn(&mut self, node: &'ast ImplItemFn) {
        let synthetic = ItemFn {
            attrs: node.attrs.clone(),
            vis: node.vis.clone(),
            modifiers: Default::default(),
            sig: node.sig.clone(),
            block: Box::new(node.block.clone()),
        };
        check_function_lines(&synthetic, self.max_lines, self.errors);
        visit::visit_impl_item_fn(self, node);
    }

    fn visit_item_foreign_mod(&mut self, node: &'ast ItemForeignMod) {
        self.errors
            .push(diag("E_UNSAFE", "extern foreign block is forbidden"));
        visit::visit_item_foreign_mod(self, node);
    }

    fn visit_item_trait(&mut self, node: &'ast ItemTrait) {
        if node.unsafety.is_some() {
            self.errors
                .push(diag("E_UNSAFE", "unsafe trait is forbidden"));
        }
        visit::visit_item_trait(self, node);
    }

    fn visit_item_impl(&mut self, node: &'ast ItemImpl) {
        if node.unsafety.is_some() {
            self.errors
                .push(diag("E_UNSAFE", "unsafe impl is forbidden"));
        }
        visit::visit_item_impl(self, node);
    }

    fn visit_item_macro(&mut self, node: &'ast ItemMacro) {
        self.errors.push(diag(
            "E_MACRO_ITEM",
            "macro_rules! or item macros are forbidden",
        ));
        visit::visit_item_macro(self, node);
    }

    fn visit_item_extern_crate(&mut self, node: &'ast ItemExternCrate) {
        self.errors
            .push(diag("E_EXTERN_CRATE", "extern crate is forbidden"));
        visit::visit_item_extern_crate(self, node);
    }

    fn visit_item_mod(&mut self, node: &'ast ItemMod) {
        self.errors
            .push(diag("E_MOD_ITEM", "nested or out-of-line mod is forbidden"));
        visit::visit_item_mod(self, node);
    }

    fn visit_item_static(&mut self, node: &'ast ItemStatic) {
        if matches!(node.mutability, StaticMutability::Mut(_)) {
            self.errors
                .push(diag("E_STATIC_MUT", "static mut is forbidden"));
        }
        visit::visit_item_static(self, node);
    }

    fn visit_item_use(&mut self, node: &'ast ItemUse) {
        let mut paths = Vec::new();
        collect_use_paths(&node.tree, "", &mut paths);
        for (p, is_glob) in paths {
            if is_glob {
                self.errors
                    .push(diag("E_WILDCARD_IMPORT", format!("wildcard import '{p}'")));
                continue;
            }
            self.check_path_str(&p, false);
            if !self.allowed.contains(p.as_str()) {
                self.errors.push(diag(
                    "E_DISALLOWED_IMPORT",
                    format!("use '{p}' is not in allowed_imports"),
                ));
            }
        }
        visit::visit_item_use(self, node);
    }

    fn visit_macro(&mut self, node: &'ast Macro) {
        let name = normalize_syn_path(&node.path);
        let leaf = name.rsplit("::").next().unwrap_or(name.as_str());
        if FORBIDDEN_MACROS.contains(&leaf) {
            self.errors.push(diag(
                "E_FORBIDDEN_MACRO",
                format!("macro '{name}!' is forbidden"),
            ));
        }
        visit::visit_macro(self, node);
    }

    fn visit_expr_path(&mut self, node: &'ast ExprPath) {
        let norm = normalize_syn_path(&node.path);
        self.check_path_str(&norm, true);
        visit::visit_expr_path(self, node);
    }

    fn visit_type_path(&mut self, node: &'ast TypePath) {
        let norm = normalize_syn_path(&node.path);
        self.check_path_str(&norm, true);
        visit::visit_type_path(self, node);
    }

    fn visit_expr_if(&mut self, node: &'ast ExprIf) {
        self.enter_nested(|v| visit::visit_expr_if(v, node));
    }

    fn visit_expr_match(&mut self, node: &'ast ExprMatch) {
        self.enter_nested(|v| visit::visit_expr_match(v, node));
    }

    fn visit_expr_for_loop(&mut self, node: &'ast ExprForLoop) {
        self.enter_nested(|v| visit::visit_expr_for_loop(v, node));
    }

    fn visit_expr_while(&mut self, node: &'ast ExprWhile) {
        self.enter_nested(|v| visit::visit_expr_while(v, node));
    }

    fn visit_expr_loop(&mut self, node: &'ast ExprLoop) {
        self.enter_nested(|v| visit::visit_expr_loop(v, node));
    }

    fn visit_expr_closure(&mut self, node: &'ast ExprClosure) {
        self.enter_nested(|v| visit::visit_expr_closure(v, node));
    }

    fn visit_expr_block(&mut self, node: &'ast ExprBlock) {
        self.enter_nested(|v| visit::visit_expr_block(v, node));
    }
}
