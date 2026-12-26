use khora_macros::Component;

#[derive(Default, Component)]
#[component(domain = Physics)]
pub struct Mass {
    #[component(whole, merge = "keep")]
    pub kilograms: f32,
}

fn main() {}
