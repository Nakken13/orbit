//! Letters that a reader cannot see, for texts that come from elsewhere.

/// Shows nothing, or changes the direction of the text that follows: what Unicode lets a font ignore
/// (`Default_Ignorable_Code_Point`), the separators of lines, and the marks of annotations. Not for the
/// letters that join others, nor for control characters.
pub fn unseen(c: char) -> bool {
    matches!(c,
        '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}' | '\u{180e}'
        | '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}'
        | '\u{3164}' | '\u{feff}' | '\u{ffa0}' | '\u{fff0}'..='\u{fffb}' | '\u{1bca0}'..='\u{1bca3}'
        | '\u{1d173}'..='\u{1d17a}' | '\u{e0000}'..='\u{e0fff}')
}

/// All that a reader cannot see, control characters and the letters that join others included.
pub fn hidden(c: char) -> bool {
    c.is_control() || unseen(c) || joins(c)
}

/// Joins or varies the letters around it, in emoji and in some scripts.
pub fn joins(c: char) -> bool {
    matches!(c, '\u{180b}'..='\u{180d}' | '\u{180f}' | '\u{200c}' | '\u{200d}' | '\u{fe00}'..='\u{fe0f}')
}
