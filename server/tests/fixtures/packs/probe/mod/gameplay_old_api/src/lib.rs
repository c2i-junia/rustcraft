//! A mod built for an older version of the mod API, `rustcraft:modapi@0.0.1`, which the host
//! refuses to load, telling to rebuild it.

wit_bindgen::generate!({
    inline: r#"
        package rustcraft:modapi@0.0.1;

        interface registry {
          command: func(name: string, usage: string);
        }

        world gameplay {
          import registry;

          export init: func();
          export command: func(name: string, args: list<string>, player: u64) -> result<string, string>;
          export save-state: func() -> list<u8>;
          export load-state: func(state: list<u8>);
        }
    "#,
});

struct Old;

impl Guest for Old {
    fn init() {
        rustcraft::modapi::registry::command("probe", "/probe");
    }

    fn command(_: String, _: Vec<String>, _: u64) -> Result<String, String> {
        Ok("old".to_owned())
    }

    fn save_state() -> Vec<u8> {
        Vec::new()
    }

    fn load_state(_: Vec<u8>) {}
}

export!(Old);
