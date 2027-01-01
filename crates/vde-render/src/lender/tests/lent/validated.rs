use std::{env, process::Command};

const LAYER: &str = "VK_LAYER_KHRONOS_validation";
const LENT: [&str; 5] = [
    "what_is_drawn_into_a_lent_picture_of_any_layout_is_what_is_seen_when_it_is_taken_back",
    "what_is_parted_into_lent_planes_of_any_layout_is_in_both_planes_when_they_are_taken_back",
    "across::a_picture_in_any_layout_one_gpu_drew_is_the_same_to_the_bit_on_another",
    "across::only_the_rows_that_are_asked_for_are_written_over",
    "decoder::films_decoded_by_the_card_are_seen_as_vde_color_says_in_every_pixel",
];

#[test]
#[ignore = "needs a GPU and the validation layers"]
fn the_validation_layers_find_nothing_wrong_with_what_is_lent() {
    let path = module_path!();
    let (_, inside) = path.split_once("::").unwrap();
    let (beside, _) = inside.rsplit_once("::").unwrap();

    for test in LENT {
        let run = Command::new(env::current_exe().unwrap())
            .args(["--ignored", "--exact", "--nocapture"])
            .arg(format!("{beside}::{test}"))
            .env("VK_INSTANCE_LAYERS", LAYER)
            .env("VK_LOADER_DEBUG", "layer")
            .output()
            .unwrap();
        let said = [run.stdout, run.stderr]
            .map(|said| String::from_utf8_lossy(&said).into_owned())
            .concat();

        assert!(said.contains("1 passed"), "{said}");

        if !said.contains(&format!("Insert instance layer \"{LAYER}\"")) {
            eprintln!("{LAYER} is not installed");
            return;
        }

        assert!(!said.contains("VUID-"), "{test}: {said}");
    }
}
