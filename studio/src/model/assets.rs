//! Pictures and sounds that come in from a file.

use super::*;

/// Where chosen files go once they are read.
pub enum Upload {
    Library(AssetKind),
    /// A scenario file and the sound card the takes join.
    Takes(String, String),
    /// The draft that names the loop.
    Loop(String),
    /// The picture for the Shop listing being edited.
    ListingPicture,
}

pub(super) const AUDIO_EXT: &[&str] = &["ogg", "mp3", "wav", "m4a", "aac", "flac", "webm"];
pub(super) const IMAGE_EXT: &[&str] = &["png", "jpg", "jpeg", "webp", "gif"];
pub(super) const DOC_EXT: &[&str] = &["pdf", "txt", "md", "html", "png", "jpg", "jpeg", "webp"];
pub(super) const ANY_EXT: &[&str] = &[
    "ogg", "mp3", "wav", "m4a", "aac", "flac", "webm", "png", "jpg", "jpeg", "webp", "gif", "pdf",
    "txt", "md", "html",
];

pub(super) fn asset_dialog(
    kind: AssetKind,
) -> (&'static str, &'static str, &'static [&'static str]) {
    match kind {
        AssetKind::Sfx | AssetKind::Music | AssetKind::Amb => ("Add audio", "Audio", AUDIO_EXT),
        AssetKind::Art | AssetKind::Portraits | AssetKind::Locations | AssetKind::Icons => {
            ("Add a picture", "Image", IMAGE_EXT)
        }
        AssetKind::Docs => ("Add a document", "Document", DOC_EXT),
        AssetKind::Shelf => ("Add an asset", "Asset", ANY_EXT),
    }
}

pub(super) fn shelf_of(name: &str) -> AssetKind {
    let ext = name
        .rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase())
        .unwrap_or_default();
    if AUDIO_EXT.contains(&ext.as_str()) {
        AssetKind::Amb
    } else if IMAGE_EXT.contains(&ext.as_str()) {
        AssetKind::Art
    } else {
        AssetKind::Docs
    }
}

impl Studio {
    pub fn pick_asset(&mut self, tx: &mut rune::Tx) {
        let kind = self.asset;
        let (title, label, exts) = asset_dialog(kind);
        let options = rune::FileDialogOptions {
            title: title.into(),
            ..Default::default()
        }
        .filter(label, exts);
        self.choose_files(options, kind == AssetKind::Sfx, Upload::Library(kind), tx);
    }

    pub fn pick_takes(&mut self, scenario_file: &str, card: &str, tx: &mut rune::Tx) {
        let to = Upload::Takes(scenario_file.to_string(), card.to_string());
        let options = rune::FileDialogOptions {
            title: "Add takes".into(),
            ..Default::default()
        }
        .filter("Audio", AUDIO_EXT);
        self.choose_files(options, true, to, tx);
    }

    pub fn pick_loop(&mut self, draft_key: &str, tx: &mut rune::Tx) {
        let options = rune::FileDialogOptions {
            title: "Upload a loop".into(),
            ..Default::default()
        }
        .filter("Audio", AUDIO_EXT);
        self.choose_files(options, false, Upload::Loop(draft_key.to_string()), tx);
    }

    pub(crate) fn choose_files(
        &mut self,
        options: rune::FileDialogOptions,
        many: bool,
        to: Upload,
        tx: &mut rune::Tx,
    ) {
        if many {
            tx.pick_files(options, move |s: &mut Studio, result, tx| match result {
                Ok(Some(files)) => s.bring_in(files, to, tx),
                Ok(None) => {}
                Err(err) => s.status = err.to_string(),
            });
        } else {
            tx.pick_file(options, move |s: &mut Studio, result, tx| match result {
                Ok(Some(file)) => s.bring_in(vec![file], to, tx),
                Ok(None) => {}
                Err(err) => s.status = err.to_string(),
            });
        }
    }

    pub(super) fn bring_in(&mut self, files: Vec<rune::FileHandle>, to: Upload, tx: &mut rune::Tx) {
        self.uploads
            .push((crate::shelf_files::read_chosen(files), to));
        self.take_uploads();
        tx.wake_after(std::time::Duration::from_millis(60));
    }

    /// Shelve the chosen files that have been read. True when one was.
    pub fn take_uploads(&mut self) -> bool {
        let mut took = false;
        for (reading, to) in std::mem::take(&mut self.uploads) {
            let files = match reading.try_recv() {
                Ok(files) => files,
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    self.uploads.push((reading, to));
                    continue;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    Err("That file could not be read.".into())
                }
            };
            took = true;
            let files = match files {
                Ok(files) => files,
                Err(err) => {
                    self.status = err;
                    continue;
                }
            };
            match to {
                Upload::Library(AssetKind::Sfx) => self.store_sfx(files),
                Upload::Library(kind) => files.iter().for_each(|file| self.store_asset(kind, file)),
                Upload::Takes(scenario, card) => self.attach_takes(&scenario, &card, files),
                Upload::ListingPicture => files
                    .iter()
                    .for_each(|file| self.take_listing_picture(file)),
                Upload::Loop(draft) => files.iter().for_each(|file| self.store_loop(&draft, file)),
            }
        }
        took
    }

    pub(super) fn store_sfx(&mut self, sources: Vec<Incoming>) {
        if sources.len() <= 1 {
            if let Some(file) = sources.first() {
                self.store_asset(AssetKind::Sfx, file);
            }
            return;
        }
        let Some(dir) = crate::audio::beside_kind(crate::assets::LIBRARY, "audio") else {
            self.status = "The library folder could not be opened.".into();
            return;
        };
        let mut stored = Vec::new();
        for source in sources {
            match crate::audio::store(&dir, &source) {
                Ok(name) => stored.push(name),
                Err(err) => self.status = err,
            }
        }
        let Some(first) = stored.first().cloned() else {
            return;
        };
        for name in &stored {
            let path = dir.join(name);
            let span = crate::audio::read_span(&path)
                .with_role(crate::audio::SoundRole::Sfx)
                .with_looping(false);
            if let Err(err) = crate::audio::write_span(&path, span) {
                self.status = err;
            }
        }
        let rest = stored.iter().skip(1).cloned().collect::<Vec<_>>();
        let span = crate::audio::LoopSpan::full()
            .with_role(crate::audio::SoundRole::Sfx)
            .with_looping(false);
        match crate::audio::create_playlist(&dir, &first, &rest, span) {
            Ok(file) => {
                self.asset = AssetKind::Sfx;
                self.archived_view = false;
                self.status = format!("{} takes in {file}.", stored.len());
            }
            Err(err) => self.status = err,
        }
    }

    pub(super) fn attach_takes(&mut self, scenario_file: &str, card: &str, sources: Vec<Incoming>) {
        let Some(dir) = crate::audio::folder(scenario_file) else {
            self.status = "This scenario has no audio folder.".into();
            return;
        };
        let mut stored = Vec::new();
        for source in sources {
            match crate::audio::store(&dir, &source) {
                Ok(name) => stored.push(name),
                Err(err) => self.status = err,
            }
        }
        if stored.is_empty() {
            if self.status.is_empty() {
                self.status = "No takes were added.".into();
            }
            return;
        }
        let stamp = if card.ends_with(".playlist.json") {
            crate::audio::read_playlist(&dir.join(card)).map(|list| list.span)
        } else {
            Some(crate::audio::read_span(&dir.join(card)))
        };
        if let Some(stamp) = stamp {
            for name in &stored {
                let path = dir.join(name);
                let current = crate::audio::read_span(&path);
                if current.role == crate::audio::SoundRole::Inferred {
                    let _ = crate::audio::write_span(
                        &path,
                        current.with_role(stamp.role).with_looping(stamp.looping),
                    );
                }
            }
        }
        let result = if card.ends_with(".playlist.json") {
            crate::audio::append_takes(&dir, card, &stored)
        } else {
            let span = crate::audio::read_span(&dir.join(card));
            crate::audio::create_playlist(&dir, card, &stored, span)
        };
        match result {
            Ok(file) => {
                self.status = format!("{} takes in {file}.", stored.len());
            }
            Err(err) => self.status = err,
        }
    }

    pub(super) fn store_asset(&mut self, kind: AssetKind, source: &Incoming) {
        let kind = if kind == AssetKind::Shelf {
            shelf_of(&source.name)
        } else {
            kind
        };
        let (folder, exts, role) = match kind {
            AssetKind::Sfx => ("audio", AUDIO_EXT, Some(crate::audio::SoundRole::Sfx)),
            AssetKind::Music => ("audio", AUDIO_EXT, Some(crate::audio::SoundRole::Music)),
            AssetKind::Amb | AssetKind::Shelf => {
                ("audio", AUDIO_EXT, Some(crate::audio::SoundRole::Amb))
            }
            AssetKind::Art => ("art", IMAGE_EXT, None),
            AssetKind::Portraits => ("portraits", IMAGE_EXT, None),
            AssetKind::Locations => ("locations", IMAGE_EXT, None),
            AssetKind::Icons => ("icons", IMAGE_EXT, None),
            AssetKind::Docs => ("docs", DOC_EXT, None),
        };
        let Some(dir) = crate::audio::beside_kind(crate::assets::LIBRARY, folder) else {
            self.status = "The library folder could not be opened.".into();
            return;
        };
        let stored = if role.is_some() {
            crate::audio::store(&dir, source)
        } else {
            crate::audio::store_file(&dir, source, exts)
        };
        match stored {
            Ok(name) => {
                if let Some(role) = role {
                    let path = dir.join(&name);
                    let span = crate::audio::read_span(&path)
                        .with_role(role)
                        .with_looping(role != crate::audio::SoundRole::Sfx);
                    if let Err(err) = crate::audio::write_span(&path, span) {
                        self.status = err;
                        return;
                    }
                }
                self.asset = kind;
                self.archived_view = false;
                self.status = format!("{name} is in the library.");
            }
            Err(err) => self.status = err,
        }
    }

    pub(super) fn store_loop(&mut self, draft_key: &str, source: &Incoming) {
        let Some(dir) = self.audio_folder() else {
            self.status = "No scenario audio folder.".into();
            return;
        };
        match crate::audio::store(&dir, source) {
            Ok(name) => {
                self.audio_menu.clear();
                self.set_draft(draft_key, &name);
                self.status = format!("Stored {name}.");
            }
            Err(err) => self.status = err,
        }
    }

    /// Copy media from another owner into the open scenario's matching shelf.
    pub fn adopt_into_open(&mut self, owner: &str, name: &str, kind: &str) -> Option<String> {
        let open = self.open_scenario()?.file.clone();
        if open.is_empty() || name.is_empty() {
            return None;
        }
        if owner == open {
            return Some(name.to_string());
        }
        let src = match kind {
            "art" | "portraits" | "locations" => crate::audio::picture_path(owner, name),
            _ => crate::audio::beside_kind(owner, kind).map(|dir| dir.join(name)),
        }
        .filter(|path| crate::shelf_files::is_file(path));
        let Some(src) = src else {
            self.status = format!("Missing {name}.");
            return None;
        };
        let dest = crate::audio::beside_kind(&open, kind)?;
        let exts: &[&str] = match kind {
            "audio" => AUDIO_EXT,
            "portraits" | "art" | "locations" => IMAGE_EXT,
            "docs" => DOC_EXT,
            _ => {
                self.status = "Can't store that here.".into();
                return None;
            }
        };
        match crate::audio::copy_file(&dest, &src, exts) {
            Ok(stored) => {
                self.status = format!("Copied {stored}.");
                Some(stored)
            }
            Err(err) => {
                self.status = err;
                None
            }
        }
    }

    /// Copy cover art into the open scenario `.art` shelf; returns `file|name`.
    pub fn adopt_scenario_art(&mut self, owner: &str, name: &str) -> Option<String> {
        let open = self.open_scenario()?.file.clone();
        if open.is_empty() || name.is_empty() {
            return None;
        }
        if owner == open {
            if crate::audio::picture_path(&open, name).is_some() {
                return Some(format!("{open}|{name}"));
            }
        }
        let local = self.adopt_into_open(owner, name, "art")?;
        Some(format!("{open}|{local}"))
    }

    /// Copy cover art into the shared library `.art` shelf; returns `library.yaml|name`.
    pub fn adopt_ruleset_art(&mut self, owner: &str, name: &str) -> Option<String> {
        use crate::assets::LIBRARY;
        if name.is_empty() {
            return None;
        }
        if owner == LIBRARY {
            if crate::audio::picture_path(LIBRARY, name).is_some() {
                return Some(format!("{LIBRARY}|{name}"));
            }
        }
        let src = crate::audio::picture_path(owner, name)
            .filter(|path| crate::shelf_files::is_file(path));
        let Some(src) = src else {
            self.status = format!("Missing {name}.");
            return None;
        };
        let dest = crate::audio::beside_kind(LIBRARY, "art")?;
        match crate::audio::copy_file(&dest, &src, IMAGE_EXT) {
            Ok(stored) => {
                self.status = format!("Copied {stored}.");
                Some(format!("{LIBRARY}|{stored}"))
            }
            Err(err) => {
                self.status = err;
                None
            }
        }
    }

    pub fn set_book_art(&mut self, art: &str) {
        if !self.book_editable() {
            self.status = "Catalog ruleset — make a copy to edit.".into();
            return;
        }
        let Some(book) = self
            .books
            .iter_mut()
            .find(|book| Some(&book.id) == self.book.as_ref())
        else {
            return;
        };
        book.art = art.to_string();
        self.dirty = true;
    }

    pub(super) fn audio_folder(&self) -> Option<std::path::PathBuf> {
        crate::audio::folder(&self.open_scenario()?.file)
    }

    pub fn add_layer(&mut self) {
        self.commit_selection();
        let Selection::Place(id) = self.selection.clone() else {
            return;
        };
        if let Some(place) = self
            .open_scenario_mut()
            .and_then(|scene| scene.places.iter_mut().find(|place| place.id == id))
        {
            place.layers.push(Layer {
                gain: "0.32".into(),
                ..Default::default()
            });
        }
        self.load_fields();
    }

    pub fn remove_layer(&mut self, index: usize) {
        self.commit_selection();
        let Selection::Place(id) = self.selection.clone() else {
            return;
        };
        if let Some(place) = self
            .open_scenario_mut()
            .and_then(|scene| scene.places.iter_mut().find(|place| place.id == id))
        {
            if index < place.layers.len() {
                place.layers.remove(index);
            }
        }
        self.load_fields();
    }
}
