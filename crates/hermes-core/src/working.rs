pub const THINKING_PHRASE: &str = "Thinking";

const PHRASES: [(&str, &str); 31] = [
    ("terminal", "Running a command"),
    ("process_manage", "Running a command"),
    ("read_terminal", "Running a command"),
    ("close_terminal", "Running a command"),
    ("execute_code", "Running code"),
    ("web_search", "Searching the web"),
    ("web_extract", "Reading a web page"),
    ("browser_cdp", "Using the browser"),
    ("browser_exec", "Using the browser"),
    ("browser_dialog", "Using the browser"),
    ("browser_vault", "Using the browser"),
    ("computer_use", "Using the computer"),
    ("read_file", "Reading a file"),
    ("write_file", "Writing a file"),
    ("patch", "Editing a file"),
    ("search_files", "Searching files"),
    ("skills_list", "Looking through skills"),
    ("skill_view", "Reading a skill"),
    ("skill_manage", "Updating a skill"),
    ("memory", "Updating memory"),
    ("todo_list", "Planning"),
    ("delegate_task", "Handing off a task"),
    ("session_search", "Searching past chats"),
    ("vision_analyze", "Looking at an image"),
    ("video_analyze", "Watching a video"),
    ("image_generate", "Making an image"),
    ("video_generate", "Making a video"),
    ("text_to_speech", "Recording audio"),
    ("cronjob_manage", "Scheduling a routine"),
    ("clarify", "Asking a question"),
    ("send_message", "Sending a message"),
];

pub fn working_phrase(tool: &str) -> String {
    let tool = tool.trim();
    if tool.is_empty() {
        return THINKING_PHRASE.to_owned();
    }
    PHRASES.iter().find(|(name, _)| *name == tool).map_or_else(
        || format!("Using {}", tool.replace(['_', '-'], " ")),
        |(_, phrase)| (*phrase).to_owned(),
    )
}

#[cfg(test)]
mod tests {
    use super::working_phrase;

    #[test]
    fn known_tools_read_as_phrases_and_unknown_tools_fall_back() {
        assert_eq!(working_phrase("web_search"), "Searching the web");
        assert_eq!(working_phrase("terminal"), "Running a command");
        assert_eq!(working_phrase("ha_call_service"), "Using ha call service");
        assert_eq!(working_phrase("  "), "Thinking");
    }
}
