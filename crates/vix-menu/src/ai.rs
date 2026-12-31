//! The AI menu.

use super::{Item, SEP};

/// The AI menu (`ai.*` actions): chat, selection helpers, edit-with-instruction,
/// doc-comment generation and the agent controls. Hidden at run time
/// when the `ai = "off"` setting is on (see [`menus_without_ai`]).
pub(super) const AI: &[Item] = &[
    Item::leaf("menu.item.ai.chat", "ai.chat", ""),
    SEP,
    Item::leaf("menu.item.ai.summarize", "ai.summarize", ""),
    Item::leaf("menu.item.ai.explain", "ai.explain", ""),
    Item::leaf("menu.item.ai.define", "ai.define", ""),
    SEP,
    Item::leaf("menu.item.ai.annotate", "ai.annotate", ""),
    Item::leaf("menu.item.ai.improve", "ai.improve", ""),
    Item::leaf(
        "menu.item.ai.edit_with_instruction",
        "ai.edit_with_instruction",
        "",
    ),
    SEP,
    Item::leaf(
        "menu.item.ai.generate_doc_comment",
        "ai.generate_doc_comment",
        "",
    ),
    SEP,
    Item::leaf("menu.item.ai.agent_start", "ai.agent_start", ""),
    Item::leaf("menu.item.ai.agent_prompt", "ai.agent_prompt", ""),
    Item::leaf(
        "menu.item.ai.agent_conversations",
        "ai.agent_conversations",
        "",
    ),
    Item::leaf("menu.item.ai.agent_resume", "ai.agent_resume", ""),
    Item::leaf("menu.item.ai.agent_plan", "ai.agent_plan", ""),
    Item::leaf("menu.item.ai.agent_plan_dock", "ai.agent_plan_dock", ""),
    Item::leaf("menu.item.ai.agent_stop", "ai.agent_stop", ""),
    Item::leaf("menu.item.ai.cancel", "ai.cancel", ""),
];
