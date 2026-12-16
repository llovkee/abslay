use std::collections::{BTreeMap, BTreeSet};

use syn::{
    Block, Expr, ExprCall, ExprMacro, File, FnArg, ImplItem, Item, LitStr, Pat, Stmt, Visibility,
};

use crate::contracts::{
    ANCHOR_PREFIX, Blake3Hex, ContractManifest, EngineError, HYGIENE_MOD_PREFIX,
    ImplementationPatch, ItemKind, UnitContract,
};

#[derive(Debug, Clone)]
pub enum AnchorBodyKind {
    TodoStub(String),
    HygieneDelegate(String),
}

pub fn inspect_unit_body(block: &Block) -> Option<AnchorBodyKind> {
    if block.stmts.len() != 1 {
        return None;
    }
    let stmt = block.stmts.first()?;
    let expr = match stmt {
        Stmt::Expr(e, _) => e,
        _ => return None,
    };
    if let Expr::Macro(ExprMacro { mac, .. }) = expr {
        return parse_todo_anchor(mac);
    }
    if let Expr::Call(ExprCall { func, .. }) = expr {
        return parse_hygiene_delegate(func);
    }
    None
}

fn parse_todo_anchor(mac: &syn::Macro) -> Option<AnchorBodyKind> {
    let path_str = mac
        .path
        .segments
        .iter()
        .map(|s| s.ident.to_string())
        .collect::<Vec<_>>()
        .join("::");
    if path_str != "todo" {
        return None;
    }
    let lit: LitStr = syn::parse2(mac.tokens.clone()).ok()?;
    let unit_id = lit.value().strip_prefix(ANCHOR_PREFIX)?.to_string();
    Some(AnchorBodyKind::TodoStub(unit_id))
}

fn parse_hygiene_delegate(func: &Expr) -> Option<AnchorBodyKind> {
    let Expr::Path(ep) = func else {
        return None;
    };
    let segs: Vec<String> = ep
        .path
        .segments
        .iter()
        .map(|s| s.ident.to_string())
        .collect();
    if segs.len() != 2 {
        return None;
    }
    let mod_seg = segs.first()?;
    let fn_seg = segs.get(1)?;
    if fn_seg != "execute" {
        return None;
    }
    let unit_id = mod_seg.strip_prefix(HYGIENE_MOD_PREFIX)?.to_string();
    Some(AnchorBodyKind::HygieneDelegate(unit_id))
}

fn match_unit_path(
    item_path: &str,
    expected_kind: ItemKind,
    actual_kind: ItemKind,
    actual_path: &str,
) -> bool {
    expected_kind == actual_kind
        && (item_path == actual_path || item_path.ends_with(&format!("::{actual_path}")))
}

pub fn validate_anchors(source: &str, manifest: &ContractManifest) -> Result<(), EngineError> {
    let file: File = syn::parse_file(source)
        .map_err(|e| EngineError::AnchorIntegrity(format!("Rust parse error: {e}")))?;

    let declared: BTreeMap<&str, &UnitContract> = manifest
        .units
        .iter()
        .map(|u| (u.unit_id.as_str(), u))
        .collect();
    let mut seen: BTreeSet<String> = BTreeSet::new();

    for item in &file.items {
        match item {
            Item::Fn(func) => {
                let name = func.sig.ident.to_string();
                check_anchored_fn(&func.block, ItemKind::FreeFn, &name, &declared, &mut seen)?;
            }
            Item::Impl(item_impl) => {
                let kind = if item_impl.trait_.is_some() {
                    ItemKind::TraitImplMethod
                } else {
                    ItemKind::InherentMethod
                };
                for sub in &item_impl.items {
                    if let ImplItem::Fn(method) = sub {
                        let name = method.sig.ident.to_string();
                        check_anchored_fn(&method.block, kind, &name, &declared, &mut seen)?;
                    }
                }
            }
            _ => {}
        }
    }

    for unit in &manifest.units {
        if !seen.contains(unit.unit_id.as_str()) {
            return Err(EngineError::AnchorIntegrity(format!(
                "missing anchor for unit '{}'",
                unit.unit_id.as_str()
            )));
        }
    }
    Ok(())
}

fn check_anchored_fn(
    block: &Block,
    kind: ItemKind,
    fn_name: &str,
    declared: &BTreeMap<&str, &UnitContract>,
    seen: &mut BTreeSet<String>,
) -> Result<(), EngineError> {
    let Some(body_kind) = inspect_unit_body(block) else {
        return Ok(());
    };
    let unit_id = match body_kind {
        AnchorBodyKind::TodoStub(id) | AnchorBodyKind::HygieneDelegate(id) => id,
    };
    let Some(unit) = declared.get(unit_id.as_str()) else {
        return Err(EngineError::AnchorIntegrity(format!(
            "orphan anchor 'abslay:unit:{unit_id}' not declared in contract.json"
        )));
    };
    if unit.item_kind != kind {
        return Err(EngineError::AnchorIntegrity(format!(
            "unit '{unit_id}' item_kind mismatch for '{fn_name}'"
        )));
    }
    if !seen.insert(unit_id.clone()) {
        return Err(EngineError::AnchorIntegrity(format!(
            "duplicate anchor for unit '{unit_id}'"
        )));
    }
    Ok(())
}

pub fn project_interface(
    source: &str,
    manifest: &ContractManifest,
) -> Result<(String, Blake3Hex), EngineError> {
    let mut file: File = syn::parse_file(source)
        .map_err(|e| EngineError::ProjectionIntegrity(format!("Rust parse error: {e}")))?;

    let declared: BTreeMap<&str, &UnitContract> = manifest
        .units
        .iter()
        .map(|u| (u.unit_id.as_str(), u))
        .collect();

    let mut kept_items = Vec::with_capacity(file.items.len());
    for item in file.items {
        if let Item::Mod(ref item_mod) = item {
            let name = item_mod.ident.to_string();
            if let Some(unit_id) = name.strip_prefix(HYGIENE_MOD_PREFIX) {
                if !matches!(item_mod.vis, Visibility::Inherited) || !declared.contains_key(unit_id)
                {
                    return Err(EngineError::ProjectionIntegrity(format!(
                        "unauthorized or non-private hygiene module '{name}'"
                    )));
                }
                continue;
            }
        }
        kept_items.push(item);
    }
    file.items = kept_items;

    let mut reset_units = BTreeSet::new();
    for item in &mut file.items {
        match item {
            Item::Fn(func) => {
                let name = func.sig.ident.to_string();
                reset_matching_unit(
                    &mut func.block,
                    ItemKind::FreeFn,
                    &name,
                    manifest,
                    &mut reset_units,
                )?;
            }
            Item::Impl(item_impl) => {
                let kind = if item_impl.trait_.is_some() {
                    ItemKind::TraitImplMethod
                } else {
                    ItemKind::InherentMethod
                };
                for sub in &mut item_impl.items {
                    if let ImplItem::Fn(method) = sub {
                        let name = method.sig.ident.to_string();
                        reset_matching_unit(
                            &mut method.block,
                            kind,
                            &name,
                            manifest,
                            &mut reset_units,
                        )?;
                    }
                }
            }
            _ => {}
        }
    }

    for unit in &manifest.units {
        if !reset_units.contains(unit.unit_id.as_str()) {
            return Err(EngineError::ProjectionIntegrity(format!(
                "anchored unit '{}' missing or invalid body during projection",
                unit.unit_id.as_str()
            )));
        }
    }

    let rendered = prettyplease::unparse(&file);
    let hex = blake3::hash(rendered.as_bytes()).to_hex().to_string();
    let digest = Blake3Hex::parse(&hex)?;
    Ok((rendered, digest))
}

fn reset_matching_unit(
    block: &mut Block,
    kind: ItemKind,
    fn_name: &str,
    manifest: &ContractManifest,
    reset_units: &mut BTreeSet<String>,
) -> Result<(), EngineError> {
    let target = manifest
        .units
        .iter()
        .find(|u| match_unit_path(&u.item_path, u.item_kind, kind, fn_name));
    let Some(unit) = target else {
        return Ok(());
    };
    let Some(body_kind) = inspect_unit_body(block) else {
        return Err(EngineError::ProjectionIntegrity(format!(
            "anchored unit '{}' body is neither canonical todo! nor hygiene delegate",
            unit.unit_id.as_str()
        )));
    };
    let found_id = match body_kind {
        AnchorBodyKind::TodoStub(id) | AnchorBodyKind::HygieneDelegate(id) => id,
    };
    if found_id != unit.unit_id.as_str() {
        return Err(EngineError::ProjectionIntegrity(format!(
            "anchored unit '{}' references mismatched id '{found_id}'",
            unit.unit_id.as_str()
        )));
    }
    let anchor_str = unit.anchor.as_str();
    let canonical: Block = syn::parse_str(&format!("{{ todo!(\"{anchor_str}\") }}"))
        .map_err(|e| EngineError::ProjectionIntegrity(format!("canonical block error: {e}")))?;
    *block = canonical;
    reset_units.insert(unit.unit_id.as_str().to_string());
    Ok(())
}

pub fn splice_hygiene_patch(
    source: &str,
    manifest: &ContractManifest,
    patch: &ImplementationPatch,
) -> Result<String, EngineError> {
    let mut file: File = syn::parse_file(source)
        .map_err(|e| EngineError::ProjectionIntegrity(format!("Rust parse error: {e}")))?;
    let unit = manifest
        .units
        .iter()
        .find(|u| u.unit_id == patch.unit_id)
        .ok_or_else(|| {
            EngineError::AnchorIntegrity(format!("unknown unit '{}'", patch.unit_id.as_str()))
        })?;

    let mod_name = format!("{HYGIENE_MOD_PREFIX}{}", unit.unit_id.as_str());
    let mut exec_sig_opt: Option<String> = None;

    for item in &mut file.items {
        match item {
            Item::Fn(func)
                if match_unit_path(
                    &unit.item_path,
                    unit.item_kind,
                    ItemKind::FreeFn,
                    &func.sig.ident.to_string(),
                ) =>
            {
                let (call_args, exec_sig) = build_delegate_parts(&func.sig, None)?;
                let delegate_block: Block = syn::parse_str(&format!(
                    "{{ {mod_name}::execute({call_args}) }}"
                ))
                .map_err(|e| EngineError::ProjectionIntegrity(format!("delegate error: {e}")))?;
                *func.block = delegate_block;
                exec_sig_opt = Some(exec_sig);
            }
            Item::Impl(item_impl) => {
                let kind = if item_impl.trait_.is_some() {
                    ItemKind::TraitImplMethod
                } else {
                    ItemKind::InherentMethod
                };
                let self_ty = &item_impl.self_ty;
                let self_ty_str = quote::quote!(#self_ty).to_string();
                for sub in &mut item_impl.items {
                    if let ImplItem::Fn(method) = sub
                        && match_unit_path(
                            &unit.item_path,
                            unit.item_kind,
                            kind,
                            &method.sig.ident.to_string(),
                        )
                    {
                        let (call_args, exec_sig) =
                            build_delegate_parts(&method.sig, Some(&self_ty_str))?;
                        let delegate_block: Block =
                            syn::parse_str(&format!("{{ {mod_name}::execute({call_args}) }}"))
                                .map_err(|e| {
                                    EngineError::ProjectionIntegrity(format!("delegate error: {e}"))
                                })?;
                        method.block = delegate_block;
                        exec_sig_opt = Some(exec_sig);
                    }
                }
            }
            _ => {}
        }
    }

    let exec_sig = exec_sig_opt.ok_or_else(|| {
        EngineError::AnchorIntegrity(format!(
            "unit '{}' item not found for splice",
            unit.unit_id.as_str()
        ))
    })?;

    file.items.retain(|it| match it {
        Item::Mod(m) => m.ident != mod_name,
        _ => true,
    });

    let mod_src = build_hygiene_module(&mod_name, &exec_sig, patch);
    let mod_item: Item = syn::parse_str(&mod_src).map_err(|e| {
        EngineError::ProjectionIntegrity(format!("hygiene module parse error: {e}"))
    })?;
    file.items.push(mod_item);

    Ok(prettyplease::unparse(&file))
}

fn build_delegate_parts(
    sig: &syn::Signature,
    self_ty: Option<&str>,
) -> Result<(String, String), EngineError> {
    let mut args = Vec::new();
    let mut params = Vec::new();
    for input in &sig.inputs {
        match input {
            FnArg::Receiver(recv) => {
                let Some(ty_name) = self_ty else {
                    return Err(EngineError::AnchorIntegrity(
                        "unexpected receiver in free_fn".to_string(),
                    ));
                };
                let recv_str = quote::quote!(#recv).to_string();
                let qual_self = qualify_type_str(ty_name);
                let param_ty = if recv_str.contains("& mut") {
                    format!("&mut {qual_self}")
                } else if recv_str.contains('&') {
                    format!("&{qual_self}")
                } else {
                    qual_self
                };
                args.push("self".to_string());
                params.push(format!("__self: {param_ty}"));
            }
            FnArg::Typed(pt) => {
                let Pat::Ident(pat_ident) = pt.pat.as_ref() else {
                    return Err(EngineError::AnchorIntegrity(
                        "unsupported parameter pattern".to_string(),
                    ));
                };
                let name = pat_ident.ident.to_string();
                let ty = qualify_type(&pt.ty);
                args.push(name.clone());
                params.push(format!("{name}: {ty}"));
            }
        }
    }
    let ret = match &sig.output {
        syn::ReturnType::Default => String::new(),
        syn::ReturnType::Type(_, ty) => format!(" -> {}", qualify_type(ty)),
    };
    Ok((
        args.join(", "),
        format!("pub(super) fn execute({}){ret}", params.join(", ")),
    ))
}

fn qualify_type(ty: &syn::Type) -> String {
    qualify_type_str(&quote::quote!(#ty).to_string())
}

fn qualify_type_str(rendered: &str) -> String {
    let primitives = [
        "u8", "u16", "u32", "u64", "u128", "usize", "i8", "i16", "i32", "i64", "i128", "isize",
        "bool", "char", "f32", "f64", "String", "str",
    ];
    if primitives.contains(&rendered)
        || rendered.contains("::")
        || rendered.starts_with('&')
        || rendered.starts_with('(')
    {
        rendered.to_string()
    } else {
        format!("super::{rendered}")
    }
}

fn build_hygiene_module(mod_name: &str, exec_sig: &str, patch: &ImplementationPatch) -> String {
    let mut out = format!("mod {mod_name} {{\n");
    for imp in &patch.imports {
        out.push_str(&format!("    use {imp};\n"));
    }
    for helper in &patch.helper_functions {
        out.push_str(&format!("    {helper}\n"));
    }
    out.push_str(&format!(
        "    {exec_sig} {{\n        {}\n    }}\n}}\n",
        patch.function_body_rust
    ));
    out
}
