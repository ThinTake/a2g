//! Declarative derive macros for the A2G Rust SDK.

use proc_macro::TokenStream;
use quote::quote;
use syn::{parse_macro_input, DeriveInput, Expr, Lit, Meta};

/// Derives `A2gToolMeta` for a struct, reading attributes such as:
/// `#[a2g(name = "backend.echo", tier = "mutate", description = "Echo message", visual_mode = "fast", undoable = false)]`
#[proc_macro_derive(A2gTool, attributes(a2g))]
pub fn derive_a2g_tool(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    let ident = &input.ident;

    let mut tool_name = ident.to_string();
    let mut description = format!("A2G tool {tool_name}");
    let mut tier = "mutate".to_string();
    let mut visual_mode = "telegraph".to_string();
    let mut execution_mode = "sync".to_string();
    let mut undoable = false;
    let mut default_cursor_hint: Option<String> = None;

    // Parse doc comments as default description if present
    let doc_comments: Vec<String> = input
        .attrs
        .iter()
        .filter_map(|attr| {
            if attr.path().is_ident("doc") {
                if let Meta::NameValue(meta) = &attr.meta {
                    if let Expr::Lit(expr_lit) = &meta.value {
                        if let Lit::Str(lit_str) = &expr_lit.lit {
                            return Some(lit_str.value().trim().to_string());
                        }
                    }
                }
            }
            None
        })
        .collect();

    if !doc_comments.is_empty() {
        description = doc_comments.join(" ");
    }

    // Parse #[a2g(...)]
    for attr in &input.attrs {
        if attr.path().is_ident("a2g") {
            let _ = attr.parse_nested_meta(|meta| {
                if meta.path.is_ident("name") {
                    let s: syn::LitStr = meta.value()?.parse()?;
                    tool_name = s.value();
                } else if meta.path.is_ident("description") {
                    let s: syn::LitStr = meta.value()?.parse()?;
                    description = s.value();
                } else if meta.path.is_ident("tier") {
                    let s: syn::LitStr = meta.value()?.parse()?;
                    tier = s.value();
                } else if meta.path.is_ident("visual_mode") {
                    let s: syn::LitStr = meta.value()?.parse()?;
                    visual_mode = s.value();
                } else if meta.path.is_ident("execution_mode") {
                    let s: syn::LitStr = meta.value()?.parse()?;
                    execution_mode = s.value();
                } else if meta.path.is_ident("undoable") {
                    let b: syn::LitBool = meta.value()?.parse()?;
                    undoable = b.value();
                } else if meta.path.is_ident("default_cursor_hint") {
                    let s: syn::LitStr = meta.value()?.parse()?;
                    default_cursor_hint = Some(s.value());
                }
                Ok(())
            });
        }
    }

    let tier_tokens = match tier.as_str() {
        "read" => quote!(::a2g_sdk::protocol::CapabilityTier::Read),
        "destructive" => quote!(::a2g_sdk::protocol::CapabilityTier::Destructive),
        _ => quote!(::a2g_sdk::protocol::CapabilityTier::Mutate),
    };

    let visual_mode_tokens = match visual_mode.as_str() {
        "fast" => quote!(::a2g_sdk::protocol::VisualMode::Fast),
        "confirm" => quote!(::a2g_sdk::protocol::VisualMode::Confirm),
        "step_by_step" => quote!(::a2g_sdk::protocol::VisualMode::StepByStep),
        _ => quote!(::a2g_sdk::protocol::VisualMode::Telegraph),
    };

    let execution_mode_tokens = match execution_mode.as_str() {
        "async_job" => quote!(Some(::a2g_sdk::protocol::ExecutionMode::AsyncJob)),
        _ => quote!(Some(::a2g_sdk::protocol::ExecutionMode::Sync)),
    };

    let cursor_hint_tokens = match default_cursor_hint.as_deref() {
        Some("default") => quote!(Some(::a2g_sdk::protocol::CursorHint::Default)),
        Some("pointer") => quote!(Some(::a2g_sdk::protocol::CursorHint::Pointer)),
        Some("text") => quote!(Some(::a2g_sdk::protocol::CursorHint::Text)),
        Some("grab") => quote!(Some(::a2g_sdk::protocol::CursorHint::Grab)),
        Some("crosshair") => quote!(Some(::a2g_sdk::protocol::CursorHint::Crosshair)),
        _ => quote!(None),
    };

    let expanded = quote! {
        impl ::a2g_sdk::tools::A2gToolMeta for #ident {
            fn tool_name() -> &'static str {
                #tool_name
            }

            fn tool_schema() -> ::a2g_sdk::protocol::GuiToolSchema {
                ::a2g_sdk::protocol::GuiToolSchema {
                    name: #tool_name.to_string(),
                    description: #description.to_string(),
                    tier: #tier_tokens,
                    default_visual_mode: #visual_mode_tokens,
                    default_cursor_hint: #cursor_hint_tokens,
                    execution_mode: #execution_mode_tokens,
                    undoable: #undoable,
                    target_element_hint: None,
                    input_schema: serde_json::json!({ "type": "object" }),
                    output_schema: None,
                }
            }
        }
    };

    TokenStream::from(expanded)
}
