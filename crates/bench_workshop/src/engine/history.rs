use super::{Command, CommandBatch, ItemId, Workshop};

/// Names are frozen when accepted, even when a later action renames the items.
#[derive(Debug, Clone)]
pub(super) struct HistoryAction {
    family: &'static str,
    roots: Vec<(ItemId, String)>,
}

impl HistoryAction {
    pub(super) fn accepted(batch: &CommandBatch, before: &Workshop) -> Self {
        let mut roots = Vec::new();
        let mut family = "workshop change";
        for command in &batch.commands {
            let ids = match command {
                Command::MoveFormation { roots } => {
                    family = "move";
                    roots.iter().map(|(id, _, _)| id).collect()
                }
                Command::MoveItem { item_id, .. } => {
                    family = "move";
                    vec![item_id]
                }
                Command::RotateItem { item_id, .. } => {
                    family = "turn";
                    vec![item_id]
                }
                Command::DeleteItem { item_id } => {
                    family = "discard";
                    vec![item_id]
                }
                Command::PutAway { item_id } => {
                    family = "store";
                    vec![item_id]
                }
                _ => continue,
            };
            for id in ids {
                if let Some(item) = before.items.get(id) {
                    roots.push((id.clone(), item.name.clone()));
                }
            }
        }
        Self { family, roots }
    }

    pub(super) fn label(&self) -> String {
        let names = self.roots.iter().map(|(_, name)| name.as_str()).collect::<Vec<_>>().join(", ");
        format!("{} {names}", self.family).trim_end().to_owned()
    }
}
