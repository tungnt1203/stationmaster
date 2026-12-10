//! Read the columns of a SeaORM entity from its source file.

use quote::ToTokens;
use syn::{Fields, Item};

#[derive(Debug)]
pub struct Column {
    pub name: String,
    /// The Rust type, without `Option`.
    pub ty: String,
    pub nullable: bool,
    pub long_text: bool,
}

pub fn columns(source: &str) -> Result<Vec<Column>, String> {
    let file = syn::parse_file(source).map_err(|e| format!("can't parse the entity: {e}"))?;
    let model = file
        .items
        .iter()
        .find_map(|item| match item {
            Item::Struct(s) if s.ident == "Model" => Some(s),
            _ => None,
        })
        .ok_or("the entity has no `Model` struct")?;
    let Fields::Named(fields) = &model.fields else {
        return Err("`Model` has no named fields".to_string());
    };

    Ok(fields
        .named
        .iter()
        .filter_map(|field| {
            let name = field.ident.as_ref()?.to_string();
            let ty = field.ty.to_token_stream().to_string().replace(' ', "");
            let inner = ty.strip_prefix("Option<").and_then(|t| t.strip_suffix('>'));
            let long_text = field.attrs.iter().any(|a| {
                a.to_token_stream()
                    .to_string()
                    .contains("column_type = \"Text\"")
            });
            Some(Column {
                name,
                nullable: inner.is_some(),
                ty: inner.unwrap_or(&ty).to_string(),
                long_text,
            })
        })
        .collect())
}
