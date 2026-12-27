// SPDX-FileCopyrightText: Copyright 2026 RAprogramm
// <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The view arena builder: nodes in a flat list, children as indices.
//!
//! Mandara draws a focus ring around a node whose `id` is set once that
//! node takes focus, and a hover tint on any node with an `action`. Both
//! belong to the host, not to this markup: a node left without an `id`
//! stays clickable and stays bare, so the views name an `id` only where a
//! ring reads as the state of a control — a button or the active tab.

use crate::mandara::plugin::{
    types::Tone,
    ui::{self, Kind}
};

/// Collects the nodes of one view.
#[derive(Default)]
pub struct Tree {
    nodes: Vec<ui::Node>
}

impl Tree {
    /// Adds an empty node of `kind` carrying `text`.
    pub fn add(&mut self, kind: Kind, text: &str) -> u32 {
        let node = ui::Node {
            id: String::new(),
            kind,
            text: text.to_string(),
            hint: String::new(),
            action: String::new(),
            value: 0.0,
            min: 0.0,
            max: 0.0,
            step: 0.0,
            index: 0,
            children: Vec::new(),
            style: ui::Style {
                width:      0.0,
                height:     0.0,
                min_width:  0.0,
                min_height: 0.0,
                padding:    0.0,
                gap:        0.0,
                radius:     0.0,
                size:       0.0,
                grow:       false,
                bold:       false,
                align:      ui::Align::Auto,
                tone:       Tone::Normal
            },
            options: Vec::new(),
            image: 0,
            marks: Vec::new(),
            disabled: false
        };
        self.nodes.push(node);
        u32::try_from(self.nodes.len() - 1).unwrap_or(u32::MAX)
    }

    /// The node at `index`, for its fields.
    pub fn node(&mut self, index: u32) -> &mut ui::Node {
        &mut self.nodes[index as usize]
    }

    /// A text label at `size` px (0 = the default size).
    pub fn text(&mut self, value: &str, size: f32) -> u32 {
        let node = self.add(Kind::Text, value);
        self.node(node).style.size = size;
        node
    }

    /// The bundled Mandara icon `name` at `size` px.
    pub fn icon(&mut self, name: &str, size: f32) -> u32 {
        let node = self.add(Kind::Icon, name);
        self.node(node).style.size = size;
        node
    }

    /// Children side by side with `gap` px between them.
    pub fn row(&mut self, gap: f32, kids: &[u32]) -> u32 {
        let node = self.add(Kind::Row, "");
        self.node(node).style.gap = gap;
        self.children(node, kids);
        node
    }

    /// Children stacked with `gap` px between them.
    pub fn column(&mut self, gap: f32, kids: &[u32]) -> u32 {
        let node = self.add(Kind::Column, "");
        self.node(node).style.gap = gap;
        self.children(node, kids);
        node
    }

    /// Children in `cols` equal columns, wrapping into rows.
    pub fn grid(&mut self, cols: u32, gap: f32, kids: &[u32]) -> u32 {
        let node = self.add(Kind::Grid, "");
        let n = self.node(node);
        n.index = cols;
        n.style.gap = gap;
        self.children(node, kids);
        node
    }

    /// A vertical scroll area filling the space its column leaves: content
    /// shorter than the area sits at the top, content taller than it
    /// scrolls. The area carries no height of its own — the host opens a
    /// panel at the size the manifest declares and the body fills whatever
    /// the window leaves after the rows above and below it.
    pub fn scroll(&mut self, kids: &[u32]) -> u32 {
        let node = self.add(Kind::Scroll, "");
        self.node(node).style.grow = true;
        self.children(node, kids);
        node
    }

    /// A fixed-width blank: the indent step that nests a row under the one
    /// above it.
    pub fn indent(&mut self, px: f32) -> u32 {
        let node = self.add(Kind::Text, "");
        self.node(node).style.width = px;
        node
    }

    /// An inset grouped section: its children read as separated rows.
    pub fn group(&mut self, kids: &[u32]) -> u32 {
        let node = self.add(Kind::Group, "");
        self.children(node, kids);
        node
    }

    /// A rounded surface card around its children.
    pub fn card(&mut self, kids: &[u32]) -> u32 {
        let node = self.add(Kind::Card, "");
        self.children(node, kids);
        node
    }

    /// Gives node `index` the children `kids`.
    pub fn children(&mut self, index: u32, kids: &[u32]) {
        self.node(index).children = kids.to_vec();
    }

    /// Paints node `index` in `tone`.
    pub fn tone(&mut self, index: u32, tone: Tone) {
        self.node(index).style.tone = tone;
    }

    /// Boldens node `index`.
    pub fn bold(&mut self, index: u32) {
        self.node(index).style.bold = true;
    }

    /// Lets node `index` take the free space.
    pub fn grow(&mut self, index: u32) {
        self.node(index).style.grow = true;
    }

    /// The finished view with `root` on top.
    pub fn view(self, root: u32, focus: &str) -> ui::View {
        ui::View {
            nodes: self.nodes,
            root,
            focus: focus.to_string()
        }
    }
}
