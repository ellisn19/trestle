const MAX_NAME_CHARS: usize = 64;

pub fn default_name(command: &str) -> String {
    command
        .split_whitespace()
        .next()
        .and_then(|program| program.rsplit('/').next())
        .filter(|name| !name.is_empty())
        .unwrap_or("shell")
        .chars()
        .take(MAX_NAME_CHARS)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_path_gives_its_program_name() {
        assert_eq!(default_name("/bin/zsh"), "zsh");
    }

    #[test]
    fn a_command_with_arguments_gives_its_program_name() {
        assert_eq!(default_name("npm run dev"), "npm");
    }

    #[test]
    fn an_empty_command_gives_shell() {
        assert_eq!(default_name(""), "shell");
        assert_eq!(default_name("   "), "shell");
    }

    #[test]
    fn a_very_long_name_is_cut_short() {
        assert_eq!(default_name(&"é".repeat(5000)), "é".repeat(64));
    }
}
