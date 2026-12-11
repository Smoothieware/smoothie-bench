//! Kinematic tree structure: `def.unknown_reference` for root, parent joints and parent links, `def.tree_cycle`
//! and `def.orphan_link`.
use super::names::Names;
use crate::definition::MachineDefinition;
use crate::finding::{DefinitionFinding, DEF_ORPHAN_LINK, DEF_TREE_CYCLE, DEF_UNKNOWN_REFERENCE};
use std::collections::{BTreeMap, BTreeSet};

/// Parent of a link as resolved from its `parent_joint`.
enum Parent {
    /// The root, or a link with no parent joint.
    None,
    /// The parent link's index.
    Link(usize),
    /// An unknown joint or link was named (already reported).
    Broken,
}

pub(super) fn check(definition: &MachineDefinition, names: &Names<'_>, out: &mut Vec<DefinitionFinding>) {
    let tree = &definition.tree;
    let root = tree.root.as_str();
    if !names.links.contains(root) {
        out.push(DefinitionFinding::new(
            DEF_UNKNOWN_REFERENCE,
            "/tree/root",
            format!("root link `{root}` does not exist"),
        ));
    }
    let link_index: BTreeMap<&str, usize> =
        tree.links.iter().enumerate().rev().map(|(i, l)| (l.link_id.as_str(), i)).collect();
    let joint_index: BTreeMap<&str, usize> =
        tree.joints.iter().enumerate().rev().map(|(i, j)| (j.joint_id.as_str(), i)).collect();
    let mut joint_broken = vec![false; tree.joints.len()];
    for (index, joint) in tree.joints.iter().enumerate() {
        let parent = joint.parent_link.as_str();
        if !link_index.contains_key(parent) {
            joint_broken[index] = true;
            out.push(DefinitionFinding::new(
                DEF_UNKNOWN_REFERENCE,
                format!("/tree/joints/{index}/parent_link"),
                format!(
                    "joint {} names parent link `{parent}`, which does not exist",
                    joint.joint_id.as_str()
                ),
            ));
        }
    }
    let mut joint_child: BTreeMap<&str, usize> = BTreeMap::new();
    let mut parents = Vec::with_capacity(tree.links.len());
    for (index, link) in tree.links.iter().enumerate() {
        let Some(joint_id) = &link.parent_joint else {
            parents.push(Parent::None);
            continue;
        };
        let path = format!("/tree/links/{index}/parent_joint");
        if link.link_id.as_str() == root {
            out.push(DefinitionFinding::new(
                DEF_TREE_CYCLE,
                path,
                format!("root link `{root}` has a parent joint"),
            ));
            parents.push(Parent::Broken);
            continue;
        }
        let Some(&joint) = joint_index.get(joint_id.as_str()) else {
            out.push(DefinitionFinding::new(
                DEF_UNKNOWN_REFERENCE,
                path,
                format!(
                    "link {} names parent joint `{}`, which does not exist",
                    link.link_id.as_str(),
                    joint_id.as_str()
                ),
            ));
            parents.push(Parent::Broken);
            continue;
        };
        if let Some(&first) = joint_child.get(joint_id.as_str()) {
            out.push(DefinitionFinding::new(
                DEF_TREE_CYCLE,
                path,
                format!(
                    "joint {} carries two links ({} and {})",
                    joint_id.as_str(),
                    tree.links[first].link_id.as_str(),
                    link.link_id.as_str()
                ),
            ));
            parents.push(Parent::Broken);
            continue;
        }
        joint_child.insert(joint_id.as_str(), index);
        if joint_broken[joint] {
            parents.push(Parent::Broken);
        } else {
            parents.push(Parent::Link(link_index[tree.joints[joint].parent_link.as_str()]));
        }
    }
    check_reachability(definition, &parents, names.links.contains(root), out);
}

/// Walks every link to the root; reports each cycle once (at its first link) and each link that ends at a
/// parentless link other than the root (not when the root itself is unknown, which is already reported).
fn check_reachability(
    definition: &MachineDefinition,
    parents: &[Parent],
    root_known: bool,
    out: &mut Vec<DefinitionFinding>,
) {
    let links = &definition.tree.links;
    let root = definition.tree.root.as_str();
    let mut reported_cycles: BTreeSet<usize> = BTreeSet::new();
    for start in 0..links.len() {
        let mut seen = BTreeSet::new();
        let mut current = start;
        let ending = loop {
            if !seen.insert(current) {
                break Walk::Cycle(current);
            }
            match parents[current] {
                Parent::Link(parent) => current = parent,
                Parent::Broken => break Walk::Broken,
                Parent::None => break Walk::End(current),
            }
        };
        match ending {
            Walk::Cycle(entry) => {
                let members = cycle_members(parents, entry);
                let first = *members.iter().next().unwrap_or(&entry);
                if members.contains(&start) && first == start && reported_cycles.insert(first) {
                    let ids: Vec<&str> = members.iter().map(|&i| links[i].link_id.as_str()).collect();
                    out.push(DefinitionFinding::new(
                        DEF_TREE_CYCLE,
                        format!("/tree/links/{start}/parent_joint"),
                        format!("links {} form a cycle", ids.join(", ")),
                    ));
                }
            }
            Walk::End(end) if root_known && links[end].link_id.as_str() != root => out.push(
                DefinitionFinding::new(
                    DEF_ORPHAN_LINK,
                    format!("/tree/links/{start}"),
                    format!("link {} is not reachable from the root `{root}`", links[start].link_id.as_str()),
                )
                .with_suggestion("give the link a parent_joint whose chain reaches the root"),
            ),
            Walk::End(_) | Walk::Broken => {}
        }
    }
}

enum Walk {
    Cycle(usize),
    Broken,
    End(usize),
}

fn cycle_members(parents: &[Parent], entry: usize) -> BTreeSet<usize> {
    let mut members = BTreeSet::new();
    let mut current = entry;
    while members.insert(current) {
        match parents[current] {
            Parent::Link(parent) => current = parent,
            Parent::None | Parent::Broken => break,
        }
    }
    members
}
