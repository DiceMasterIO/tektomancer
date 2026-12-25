pub(crate) mod fixtures;

use super::*;
use crate::hydrology::{
    annual_records::RecordError, annual_topology::TopologyError, extraction::ExtractError,
    fine_flow::FlowError, flow_adjacency::AdjacencyError, flow_metrics::MetricsError,
    handoff::HandoffError, hierarchy::BuildError::Backend, hierarchy_disk, mst::MstError,
    ocean::OceanError, scratch::FileError, witness_binding::BindingError,
};
use crate::{continent::build_continent, temp::Temp};
use fixtures::{refusal, world};
use flow_disk::CreateError as FlowCreateError;
use shared_solve::SharedError;
use std::{error::Error, fs, io};
use {final_index::IndexError, routing::RoutingError, routing_disk::CreateError};

/// The first of five candidates past the land and the river gate is taken.
#[test]
fn a_rejected_continent_is_rerolled() {
    let accept = |seed| accept_continent(seed, world(64, 64), 0, None, 0);
    // Seed 353 fails on land, then twice for want of a river.
    for (seed, attempt) in [(363, 0), (384, 2), (353, 3)] {
        let expected = build_continent(seed, world(64, 64), attempt);
        let land = expected.grid.land_fraction_permille();
        let rivers = extract_rivers(&expected.grid, &expected.hydrology);
        assert_eq!(accept(seed).unwrap(), (expected, land, rivers));
    }
    for (seed, reason) in [
        (348, "land fraction 94 per mille outside 250..=900"),
        (340, "no major river reaches the sea"),
    ] {
        let reason = format!("{reason} after 5 candidate(s)");
        assert!(refusal(accept(seed)).ends_with(&reason));
    }
    for (land, accepted) in [(9, false), (10, true), (36, true), (37, false)] {
        let heights = (0..40).map(|x| i32::from(x < land)).collect();
        let grid = ContinentGrid::from_heights(40, 1, heights).unwrap();
        assert_eq!(land_gate(&grid).is_ok(), accepted, "{land} of 40");
    }
}

/// Requests refused up front leave the parent directory empty, and an
/// existing directory as it was.
#[test]
fn a_refused_request_writes_nothing() {
    let (dir, config) = (Temp::new(), GenerateConfig::MICRO);
    let out = dir.join("world");
    let (mut little, fine) = (HydrologyLimits::default(), FineDeliveryLimits::default());
    little.ram_bytes = 0;
    let [mut ram, mut file, mut world, mut scratch] = [fine; 4];
    ram.source.max_ram_bytes = 0;
    file.source.max_file_bytes = 0;
    world.world = little;
    scratch.world.combined_scratch_bytes = 0;
    assert!(generate_world_with_limits(1, config, &out, little).is_err());
    for limits in [ram, file, world, scratch] {
        for recipe in [FineRecipe::Valleys, FineRecipe::DEFAULT] {
            assert!(generate_world_with_fine_recipe(1, config, &out, limits, recipe).is_err());
        }
    }
    assert_eq!(fs::read_dir(&*dir).unwrap().count(), 0);

    fs::create_dir(&out).unwrap();
    fs::write(out.join("mine"), "kept").unwrap();
    for refused in [
        generate_world(1, config, &out),
        generate_world_with_fine_source(1, config, &out, fine),
    ] {
        assert!(refusal(refused).contains("not empty"));
    }
    assert_eq!(fs::read(out.join("mine")).unwrap(), b"kept");
    let files = |dir: &Path| fs::read_dir(dir).unwrap().count();
    assert_eq!((files(&dir), files(&out)), (1, 1));
}

/// Each layer is charged its bytes and four calls before its file exists.
#[test]
fn final_writes_stay_in_their_envelope() {
    let dir = Temp::new();
    let output = WorldOutput::begin(&dir).unwrap();
    let (layer, file) = (Path::new("layer"), dir.join("layer"));
    for (byte_limit, operation_limit, fits) in [(13, 24, false), (14, 23, false), (14, 24, true)] {
        let mut writes = FinalWrites {
            bytes: 10,
            operations: 20,
            byte_limit,
            operation_limit,
        };
        let written = final_writes::write_file(&output, layer, b"four", &mut writes);
        assert_eq!((written.is_ok(), file.exists()), (fits, fits));
        assert_eq!(writes.operations, if fits { 24 } else { 20 });
    }
}

/// Every stage wraps the original failure instead of describing it.
#[test]
fn no_stage_hides_the_original_error() {
    let io = || io::Error::other("cause");
    let file = || FileError::Io {
        path: "file".into(),
        source: io(),
    };
    let routing = || routing_disk::DiskError::from(file());
    let flow = || flow_disk::FlowDiskError::from(file());
    let rows = || hierarchy_disk::DiskError::from(file());
    let tiles = || prepared_files::PreparedError::from(file());
    let adjacency = || ExtractError::Adjacency(AdjacencyError::Routing(routing()));
    let stage = |error: SharedError| Box::new(GenError::from(error)) as Box<dyn Error>;
    let errors: Vec<Box<dyn Error>> = vec![
        stage(SharedError::RoutingCreate(CreateError::Input(tiles()))),
        stage(SharedError::Routing(routing())),
        stage(SharedError::Ocean(OceanError::Storage(routing()))),
        stage(SharedError::Route(RoutingError::Storage(routing()))),
        stage(SharedError::Mst(MstError::Routing(routing()))),
        stage(SharedError::Binding(BindingError::Source(routing()))),
        stage(SharedError::Hierarchy(Backend(HandoffError::Storage(
            rows(),
        )))),
        stage(SharedError::HierarchyStore(rows())),
        stage(SharedError::Topology(TopologyError::Input(rows()))),
        stage(SharedError::Records(RecordError::Source(routing()))),
        stage(SharedError::FlowCreate(FlowCreateError::Storage(flow()))),
        stage(SharedError::FlowStore(flow())),
        stage(SharedError::Flow(FlowError::Store(flow()))),
        stage(SharedError::Metrics(MetricsError::Store(flow()))),
        Box::new(GenError::Index(IndexError::Extract(adjacency()))),
        Box::new(GenError::Area(area_output::AreaError::Extract(adjacency()))),
        Box::new(annual_source::CellSourceError::Routing(io())),
        Box::new(FlowCreateError::Input(io())),
    ];
    for error in errors {
        let causes = std::iter::successors(error.source(), |&cause| cause.source());
        assert!(causes.last().unwrap().is::<io::Error>(), "{error:?}");
    }
}
