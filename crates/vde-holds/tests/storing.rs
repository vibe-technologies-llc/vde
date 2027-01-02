use serde_json::json;
use vde_holds::{Amount, Error, Rubbish, Thrown, Untagged};

use crate::world::{Daemon, Daemonised, ID, answer, empty, refusal};

#[test]
fn images_volumes_and_networks_are_listed() {
    let daemon = Daemon::of(Daemonised::Podman, |asked| match asked.path() {
        "/images/json" => answer(
            200,
            &json!([
                {"Id": "sha256:1", "RepoTags": ["a:1"], "Created": 1, "Size": 10, "SharedSize": -1, "Labels": null, "Containers": 2},
                {"Id": "sha256:2", "RepoTags": ["<none>:<none>"], "Size": 5},
                {"Id": "sha256:3", "RepoTags": null},
            ]),
        ),
        "/volumes" => answer(
            200,
            &json!({"Volumes": [{"Name": "v", "Driver": "local", "Mountpoint": "/m", "CreatedAt": "2027-01-02T02:41:01+03:00", "Labels": {}, "Options": null}], "Warnings": []}),
        ),
        "/networks" => answer(
            200,
            &json!([
                {"Name": "bridge", "Id": "1", "Driver": "bridge", "IPAM": {"Config": [{"Subnet": "10.88.0.0/16"}]}},
                {"Name": "mine", "Id": "2", "Internal": true, "IPAM": {"Config": null}},
            ]),
        ),
        _ => empty(204),
    });
    let client = daemon.client();

    let images = client.images().expect("images");
    let volumes = client.volumes().expect("volumes");
    let networks = client.networks().expect("networks");

    assert_eq!(images[0].containers, Some(2));
    assert_eq!(images[0].shared, None);
    assert!(images[1].is_dangling() && images[2].is_dangling());
    assert_eq!(volumes[0].folder.as_deref(), Some("/m"));
    assert!(volumes[0].created.is_some());
    assert!(networks[0].predefined && !networks[1].predefined);
    assert_eq!(networks[0].subnets, ["10.88.0.0/16"]);
    assert!(networks[1].internal && networks[1].subnets.is_empty());
}

#[test]
fn a_volume_list_of_docker_without_volumes_is_empty() {
    let daemon = Daemon::of(Daemonised::Docker, |_| {
        answer(200, &json!({"Volumes": null, "Warnings": null}))
    });

    assert!(daemon.client().volumes().expect("none").is_empty());
}

#[test]
fn images_volumes_and_networks_are_removed() {
    let daemon = Daemon::of(Daemonised::Docker, |asked| {
        if asked.path().starts_with("/images/") {
            answer(200, &json!([{"Untagged": "a:1"}, {"Deleted": "sha256:1"}]))
        } else {
            empty(204)
        }
    });
    let client = daemon.client();

    let removed = client
        .remove_image("ghcr.io/a/b:1", false)
        .expect("removed");

    client
        .remove_image("a/../../volumes/v", true)
        .expect("removed");
    client.remove_volume("v", false).expect("removed");
    client.remove_network("mine").expect("removed");

    assert_eq!(
        removed,
        [
            Untagged::Name("a:1".to_owned()),
            Untagged::Deleted("sha256:1".to_owned())
        ]
    );
    assert_eq!(
        daemon.lines(),
        [
            "DELETE /images/ghcr.io/a/b:1?force=false",
            "DELETE /images/a%2F%2E%2E%2F%2E%2E%2Fvolumes%2Fv?force=true",
            "DELETE /volumes/v?force=false",
            "DELETE /networks/mine",
        ]
    );
}

#[test]
fn what_is_in_use_is_said_to_be_by_which() {
    let daemon = Daemon::of(Daemonised::Docker, move |asked| match asked.path() {
        "/images/a?force=false" => refusal(
            409,
            &format!(
                "conflict: unable to delete a (must be forced) - image is being used by stopped container {ID}"
            ),
        ),
        "/volumes/v?force=false" => refusal(
            409,
            &format!(
                "volume v is being used by the following container(s): {ID}: volume is being used"
            ),
        ),
        "/networks/podman" => refusal(
            500,
            "\"podman\" has associated containers with it. Use -f to forcibly delete containers and pods: network is being used",
        ),
        "/networks/n" => refusal(
            403,
            "error while removing network: network n has active endpoints",
        ),
        _ => refusal(404, "not found"),
    });
    let client = daemon.client();

    let image = client.remove_image("a", false).expect_err("in use");
    let volume = client.remove_volume("v", false).expect_err("in use");
    let podman = client.remove_network("podman").expect_err("in use");
    let docker = client.remove_network("n").expect_err("refused");

    assert!(matches!(image, Error::InUse { by, .. } if by == [ID]));
    assert!(matches!(volume, Error::InUse { by, .. } if by == [ID]));
    assert!(matches!(podman, Error::InUse { by, .. } if by.is_empty()));
    assert!(matches!(docker, Error::Refused { status: 403, .. }));
    assert!(matches!(
        client.remove_image("z", false),
        Err(Error::NoSuchImage { .. })
    ));
    assert!(matches!(
        client.remove_volume("z", false),
        Err(Error::NoSuchVolume { .. })
    ));
    assert!(matches!(
        client.remove_network("z"),
        Err(Error::NoSuchNetwork { .. })
    ));
}

#[test]
fn what_can_be_thrown_away_is_told_with_how_much_it_frees() {
    let daemon = Daemon::of(Daemonised::Docker, |asked| match asked.path() {
        "/system/df" => answer(
            200,
            &json!({
                "LayersSize": 100,
                "Images": [
                    {"Id": "used", "RepoTags": ["a:1"], "Size": 50, "Containers": 1},
                    {"Id": "unused", "RepoTags": ["b:1"], "Size": 30, "SharedSize": 10, "Containers": 0},
                    {"Id": "dangling", "RepoTags": ["<none>:<none>"], "Size": 7, "Containers": 0},
                ],
                "Containers": [
                    {"Id": "r", "State": "running", "SizeRw": 1000},
                    {"Id": "e", "State": "exited", "SizeRw": 11},
                    {"Id": "c", "State": "created"},
                ],
                "Volumes": [
                    {"Name": "u", "UsageData": {"RefCount": 1, "Size": 500}},
                    {"Name": "f", "UsageData": {"RefCount": 0, "Size": 13}},
                    {"Name": "unknown", "UsageData": {"RefCount": 0, "Size": -1}},
                ],
                "BuildCache": [{"Size": 3, "InUse": false}, {"Size": 99, "InUse": true}],
            }),
        ),
        "/containers/json?all=true" => answer(
            200,
            &json!([{"Id": "r", "NetworkSettings": {"Networks": {"taken": {}}}}]),
        ),
        "/networks" => answer(
            200,
            &json!([{"Name": "bridge", "Id": "1"}, {"Name": "taken", "Id": "2"}, {"Name": "idle", "Id": "3"}]),
        ),
        _ => empty(204),
    });

    let reclaimable = daemon.client().reclaimable().expect("reckoned");

    let amount = |count, bytes| Amount { count, bytes };

    assert_eq!(
        reclaimable,
        [
            (Rubbish::StoppedContainers, amount(2, 11)),
            (Rubbish::DanglingImages, amount(1, 7)),
            (Rubbish::UnusedImages, amount(2, 27)),
            (Rubbish::UnusedVolumes, amount(2, 13)),
            (Rubbish::UnusedNetworks, amount(1, 0)),
            (Rubbish::BuildCache, amount(1, 3)),
        ]
    );
}

#[test]
fn what_is_thrown_away_is_asked_for_and_told() {
    let daemon = Daemon::of(Daemonised::Podman, |asked| {
        let path = asked.path();

        if path.starts_with("/containers/prune") {
            answer(
                200,
                &json!({"ContainersDeleted": ["a"], "SpaceReclaimed": 5}),
            )
        } else if path.starts_with("/images/prune") {
            answer(
                200,
                &json!({"ImagesDeleted": [{"Untagged": "x"}, {"Deleted": "y"}], "SpaceReclaimed": 6}),
            )
        } else if path.starts_with("/volumes/prune") {
            answer(200, &json!({"VolumesDeleted": [], "SpaceReclaimed": 0}))
        } else if path.starts_with("/networks/prune") {
            answer(200, &json!({"NetworksDeleted": ["n"]}))
        } else {
            refusal(404, "Not Found")
        }
    });
    let client = daemon.client();
    let thrown = |items: &[&str], freed| Thrown {
        items: items.iter().map(|item| (*item).to_owned()).collect(),
        freed,
    };

    let all = [
        (Rubbish::StoppedContainers, thrown(&["a"], 5)),
        (Rubbish::DanglingImages, thrown(&["x", "y"], 6)),
        (Rubbish::UnusedImages, thrown(&["x", "y"], 6)),
        (Rubbish::UnusedVolumes, thrown(&[], 0)),
        (Rubbish::UnusedNetworks, thrown(&["n"], 0)),
        (Rubbish::BuildCache, thrown(&[], 0)),
    ];

    for (rubbish, expected) in all {
        assert_eq!(client.throw_away(rubbish).expect("thrown"), expected);
    }

    assert_eq!(
        daemon.lines(),
        [
            "POST /containers/prune",
            "POST /images/prune",
            "POST /images/prune?filters=%7B%22dangling%22%3A%5B%22false%22%5D%7D",
            "POST /volumes/prune?filters=%7B%22all%22%3A%5B%22true%22%5D%7D",
            "POST /networks/prune",
            "POST /build/prune",
        ]
    );
}
