//! Google Material Symbols Outlined 400, @material-symbols/svg-400 v0.51.0.
//! Material paths use a -960 baseline offset. See assets/material/LICENSE.
macro_rules! glyph {
    ($name:ident,$file:literal) => {
        pub static $name: super::Icon = super::Icon {
            name: $file,
            path: super::IconPath::Material(|| {
                possu_core::asset_text!(concat!("assets/material/", $file, ".svg"))
            }),
        };
    };
}
glyph!(DESIGN_SERVICES, "design_services");
glyph!(CODE, "code");
glyph!(TERMINAL, "terminal");
glyph!(DRAFT, "draft");
glyph!(DESCRIPTION, "description");
glyph!(DESKTOP_WINDOWS, "desktop_windows");
glyph!(DOWNLOAD, "download");
glyph!(VIDEOCAM, "videocam");
glyph!(FOLDER, "folder");
glyph!(SEARCH, "search");
glyph!(PICTURE_AS_PDF, "picture_as_pdf");
glyph!(TABLE_CHART, "table_chart");
glyph!(HARD_DRIVE, "hard_drive");
glyph!(SCHEDULE, "schedule");
glyph!(OPEN_IN_NEW, "open_in_new");
glyph!(FOLDER_OPEN, "folder_open");
glyph!(CONTENT_COPY, "content_copy");
glyph!(KEEP, "keep");
glyph!(CHECK_CIRCLE, "check_circle");
glyph!(TUNE, "tune");
glyph!(DATABASE, "database");
glyph!(KEYBOARD, "keyboard");
glyph!(PALETTE, "palette");
glyph!(REFRESH, "refresh");
glyph!(CREATE_NEW_FOLDER, "create_new_folder");
glyph!(CODE_BLOCKS, "code_blocks");
glyph!(CLOSE, "close");
glyph!(ADD, "add");
glyph!(APPS, "apps");
glyph!(LINK, "link");
glyph!(LOCK, "lock");
glyph!(CONTRAST, "contrast");
glyph!(DELETE_FOREVER, "delete_forever");
glyph!(DELETE_SWEEP, "delete_sweep");
glyph!(SPEED, "speed");
glyph!(SETTINGS, "settings");
glyph!(HISTORY, "history");
pub static CROP: super::Icon = super::Icon {
    name: "crop",
    path: super::IconPath::Material(
        || r#"<path d="M200-760H40V-680H200V-280Q200-200 280-200H680V-40H760V-200H920V-280H280V-920H200ZM360-760V-680H680V-360H760V-680Q760-760 680-760Z"/>"#,
    ),
};
glyph!(STRAIGHTEN, "straighten");
glyph!(COLORIZE, "colorize");
glyph!(ARROW_BACK, "arrow_back");
glyph!(ARROW_FORWARD, "arrow_forward");
glyph!(ARROW_UPWARD, "arrow_upward");
glyph!(LIGHT_MODE, "light_mode");
glyph!(DARK_MODE, "dark_mode");
glyph!(IMAGE, "image");
glyph!(MOVIE, "movie");
glyph!(DATA_OBJECT, "data_object");
