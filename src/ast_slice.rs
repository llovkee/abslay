use std::collections::BTreeMap;

use syn::{File, Item};

use crate::contracts::{
    AnchorId, ContractManifest, Diagnostic, EngineError, HygieneModuleName, PurityMode, TaskSlice,
    UnitId,
};

pub fn extract_slice(
    source: &str,
    manifest: &ContractManifest,
    unit_id: &UnitId,
    attempt: u8,
    max_attempts: u8,
    prior_diagnostics: &[Diagnostic],
) -> Result<TaskSlice, EngineError> {
    let file: File = syn::parse_file(source)
        .map_err(|e| EngineError::AnchorIntegrity(format!("Rust parse error: {e}")))?;

    let unit = manifest
        .units
        .iter()
        .find(|u| &u.unit_id == unit_id)
        .ok_or_else(|| {
            EngineError::AnchorIntegrity(format!("unknown unit_id '{}'", unit_id.as_str()))
        })?;

    let aliases = collect_type_aliases(&file);
    let reachable_types_rust = build_reachable_types(&file, &aliases);
    let expanded_port_traits_rust = match unit.complexity_limits.purity_mode {
        PurityMode::Pure => String::new(),
        PurityMode::PortOrchestrated => {
            extract_port_traits(&file, &unit.complexity_limits.effect_trait_bounds)
        }
    };
    let (enclosing_impl_header_rust, function_signature_rust) =
        find_function_signature(&file, &unit.item_path, &aliases)?;

    Ok(TaskSlice {
        unit_id: unit.unit_id.clone(),
        anchor: AnchorId::for_unit(&unit.unit_id),
        item_kind: unit.item_kind,
        enclosing_impl_header_rust,
        purity_mode: unit.complexity_limits.purity_mode,
        hygiene_module_name: HygieneModuleName::for_unit(&unit.unit_id),
        attempt,
        max_attempts,
        reachable_types_rust,
        expanded_port_traits_rust,
        function_signature_rust,
        preconditions: unit.preconditions.clone(),
        postconditions: unit.postconditions.clone(),
        invariants: unit.invariants.clone(),
        arithmetic_invariants: vec![
            "Use checked_* or saturating_* arithmetic exclusively; overflow and panics are denied."
                .to_string(),
        ],
        allowed_imports: unit.allowed_imports.clone(),
        max_lines: unit.complexity_limits.max_lines.get(),
        max_nesting_depth: unit.complexity_limits.max_nesting_depth.get(),
        prior_diagnostics: prior_diagnostics.to_vec(),
    })
}

fn collect_type_aliases(file: &File) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for item in &file.items {
        if let Item::Type(ty_item) = item {
            let name = ty_item.ident.to_string();
            let target_ty = &ty_item.ty;
            let clean = quote::quote!(#target_ty).to_string();
            map.insert(name, clean);
        }
    }
    map
}

fn build_reachable_types(file: &File, aliases: &BTreeMap<String, String>) -> String {
    let mut out = String::new();
    for item in &file.items {
        if matches!(item, Item::Struct(_) | Item::Enum(_)) {
            let wrapper = File {
                shebang: None,
                frontmatter: None,
                attrs: Vec::new(),
                items: vec![item.clone()],
            };
            out.push_str(&prettyplease::unparse(&wrapper));
        }
    }
    for (alias, target) in aliases {
        out.push_str(&format!("// inlined alias: {alias} = {target}\n"));
    }
    if out.is_empty() {
        out.push_str("// primitive types only\n");
    }
    out
}

fn extract_port_traits(file: &File, bounds: &[String]) -> String {
    let mut out = String::new();
    for item in &file.items {
        let Item::Trait(tr) = item else {
            continue;
        };
        let name = tr.ident.to_string();
        if bounds.iter().any(|b| b == &name) {
            let wrapper = File {
                shebang: None,
                frontmatter: None,
                attrs: Vec::new(),
                items: vec![Item::Trait(tr.clone())],
            };
            out.push_str(&prettyplease::unparse(&wrapper));
        }
    }
    out
}

fn find_function_signature(
    file: &File,
    item_path: &str,
    aliases: &BTreeMap<String, String>,
) -> Result<(String, String), EngineError> {
    for item in &file.items {
        match item {
            Item::Fn(func) => {
                let name = func.sig.ident.to_string();
                if item_path == name || item_path.ends_with(&format!("::{name}")) {
                    let sig = &func.sig;
                    return Ok((
                        String::new(),
                        inline_aliases(quote::quote!(#sig).to_string(), aliases),
                    ));
                }
            }
            Item::Impl(item_impl) => {
                let self_ty = &item_impl.self_ty;
                let header = match &item_impl.trait_ {
                    Some((path, _)) => format!(
                        "impl {} for {}",
                        quote::quote!(#path),
                        quote::quote!(#self_ty)
                    ),
                    None => format!("impl {}", quote::quote!(#self_ty)),
                };
                for sub in &item_impl.items {
                    if let syn::ImplItem::Fn(method) = sub {
                        let name = method.sig.ident.to_string();
                        if item_path == name || item_path.ends_with(&format!("::{name}")) {
                            let sig = &method.sig;
                            return Ok((
                                header,
                                inline_aliases(quote::quote!(#sig).to_string(), aliases),
                            ));
                        }
                    }
                }
            }
            _ => {}
        }
    }
    Err(EngineError::AnchorIntegrity(format!(
        "function '{item_path}' not found in interface source"
    )))
}

fn inline_aliases(mut rendered: String, aliases: &BTreeMap<String, String>) -> String {
    for (alias, target) in aliases {
        rendered = rendered.replace(alias, target);
    }
    rendered
}
