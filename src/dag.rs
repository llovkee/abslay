use std::collections::{BTreeMap, BTreeSet};

use petgraph::algo::is_cyclic_directed;
use petgraph::graph::{DiGraph, NodeIndex};

use crate::contracts::{ContractManifest, EngineError, UnitId};

pub fn plan_waves(manifest: &ContractManifest) -> Result<Vec<Vec<UnitId>>, EngineError> {
    let mut graph = DiGraph::<UnitId, ()>::new();
    let mut index_map: BTreeMap<UnitId, NodeIndex> = BTreeMap::new();

    for unit in &manifest.units {
        if index_map.contains_key(&unit.unit_id) {
            return Err(EngineError::AnchorIntegrity(format!(
                "duplicate unit_id '{}'",
                unit.unit_id.as_str()
            )));
        }
        let idx = graph.add_node(unit.unit_id.clone());
        index_map.insert(unit.unit_id.clone(), idx);
    }

    for unit in &manifest.units {
        let Some(&to_idx) = index_map.get(&unit.unit_id) else {
            continue;
        };
        for dep in &unit.depends_on {
            let Some(&from_idx) = index_map.get(dep) else {
                return Err(EngineError::UnknownDependency {
                    unit_id: unit.unit_id.as_str().to_string(),
                    missing_dep: dep.as_str().to_string(),
                });
            };
            graph.add_edge(from_idx, to_idx, ());
        }
    }

    if is_cyclic_directed(&graph) {
        return Err(EngineError::CyclicGraph(
            "cyclic depends_on edges detected in contract.json".to_string(),
        ));
    }

    build_topological_waves(manifest)
}

fn build_topological_waves(manifest: &ContractManifest) -> Result<Vec<Vec<UnitId>>, EngineError> {
    let mut remaining: BTreeMap<UnitId, Vec<UnitId>> = manifest
        .units
        .iter()
        .map(|u| (u.unit_id.clone(), u.depends_on.clone()))
        .collect();
    let mut committed: BTreeSet<UnitId> = BTreeSet::new();
    let mut waves: Vec<Vec<UnitId>> = Vec::new();

    while !remaining.is_empty() {
        let ready: Vec<UnitId> = remaining
            .iter()
            .filter(|(_, deps)| deps.iter().all(|d| committed.contains(d)))
            .map(|(id, _)| id.clone())
            .collect();

        if ready.is_empty() {
            return Err(EngineError::CyclicGraph(
                "unresolvable dependency cycle in wave planning".to_string(),
            ));
        }

        for id in &ready {
            remaining.remove(id);
            committed.insert(id.clone());
        }
        waves.push(ready);
    }

    Ok(waves)
}
