//! The config lines a definition needs for one module, taken from the generator so that a suggested fix and a
//! generated file agree (spec 08 8.11).
use super::rules::Ctx;
use super::Suggestion;
use crate::smoothie::{generate_config, hex, ConfigDocument, ConfigEdit, SectionMap};

/// The generated config of the machine, when the generator accepts it.
pub(super) fn generated(ctx: &Ctx<'_>) -> Option<ConfigDocument> {
    generate_config(ctx.definition, ctx.board).ok().map(|text| ConfigDocument::parse_str(&text))
}

fn edits(section: &str, instance: Option<&str>, map: &SectionMap) -> Vec<ConfigEdit> {
    map.iter()
        .map(|(key, located)| ConfigEdit::SetKey {
            section: section.to_owned(),
            key: instance.map_or_else(|| key.clone(), |i| format!("{i}.{key}")),
            value: located.value.clone(),
        })
        .collect()
}

/// Suggests writing the generated `section` (or its `instance`) into `config.ini`; nothing when the generator
/// writes no such block.
pub(super) fn add_block(ctx: &mut Ctx<'_>, document: &ConfigDocument, section: &str, instance: Option<&str>) {
    let Some(source) = generated(ctx) else { return };
    let edits = match instance {
        Some(name) => source.sub_sections(section).get(name).map(|map| edits(section, Some(name), map)),
        None => source.section(section).map(|map| edits(section, None, &map)),
    };
    let block = instance.map_or_else(|| format!("[{section}]"), |i| format!("[{section}] {i}"));
    offer(ctx, document, &block, edits.unwrap_or_default());
}

/// As [`add_block`] for several instances of one section, as one fix.
pub(super) fn add_blocks(ctx: &mut Ctx<'_>, document: &ConfigDocument, section: &str, instances: &[&str]) {
    let Some(source) = generated(ctx) else { return };
    let blocks = source.sub_sections(section);
    let edits = instances
        .iter()
        .filter_map(|name| Some(edits(section, Some(name), blocks.get(*name)?)))
        .flatten()
        .collect();
    offer(ctx, document, &format!("[{section}] {}", instances.join(", ")), edits);
}

fn offer(ctx: &mut Ctx<'_>, document: &ConfigDocument, block: &str, edits: Vec<ConfigEdit>) {
    if edits.is_empty() {
        return;
    }
    ctx.suggest(Suggestion::EditConfig {
        description: format!("Add the {block} lines"),
        base_hash: Some(hex(&document.source_hash)),
        edits,
    });
}

/// Suggests setting keys of one section.
pub(super) fn set_keys(
    ctx: &mut Ctx<'_>,
    document: &ConfigDocument,
    description: String,
    section: &str,
    pairs: &[(String, String)],
) {
    ctx.suggest(Suggestion::EditConfig {
        description,
        base_hash: Some(hex(&document.source_hash)),
        edits: pairs
            .iter()
            .map(|(key, value)| ConfigEdit::SetKey {
                section: section.to_owned(),
                key: key.clone(),
                value: value.clone(),
            })
            .collect(),
    });
}
