use khora_macros::Component;

#[derive(Default, Component)]
#[component(no_serializable)]
pub struct Mass {
    #[component(merge = "highest")]
    pub kilograms: f32,
}

fn main() {}
