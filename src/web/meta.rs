//! What the interface needs to draw itself.

use axum::{extract::State, http::HeaderMap, Json};
use serde_json::{json, Value};

use super::{auth::Admin, locale::Lang, StationState};
use crate::Action;

/// The panel's text. Public: the sign-in page needs it.
pub(super) async fn locale(State(state): State<StationState>, headers: HeaderMap) -> Json<Value> {
    let lang = Lang::of(&state, &headers);
    let offered: Vec<_> = state
        .station
        .locales
        .iter()
        .map(|code| {
            let name = state.station.translations[code].t("language.name", &[]);
            json!({ "code": code, "name": name })
        })
        .collect();
    Json(json!({
        "title": state.station.title,
        "locale": lang.code,
        "locales": offered,
        "messages": lang.messages.0,
    }))
}

/// The resources this user may read, their fields, and what the user may do.
pub(super) async fn meta(admin: Admin, State(state): State<StationState>) -> Json<Value> {
    let messages = &admin.lang.messages;
    let mut readable = Vec::new();
    for resource in &state.station.resources {
        if admin.may(&state, resource, Action::Read).await {
            readable.push(resource.for_user(&state.ctx, &admin.pid).await);
        }
    }

    let mut resources = Vec::new();
    for r in &readable {
        let hidden = admin.hidden_targets(&state, r).await;
        let fields: Vec<_> = r
            .fields
            .iter()
            .map(|f| {
                let mut field = messages.field(r, f);
                // Nothing to link to or filter by.
                if f.target
                    .as_ref()
                    .is_some_and(|t| hidden.contains(t.resource.as_str()))
                {
                    field.target = None;
                    field.filterable = false;
                }
                field
            })
            .collect();
        let has_many: Vec<_> = r
            .has_many
            .iter()
            .filter(|m| {
                readable.iter().any(|other| {
                    other.name == m.resource && other.fields.iter().any(|f| f.key == m.key)
                })
            })
            .collect();
        let mut actions = Vec::new();
        for action in &r.actions {
            if admin.may(&state, r, action.requires).await {
                let fields: Vec<_> = action.fields.iter().map(|f| messages.field(r, f)).collect();
                actions.push(json!({
                    "key": action.key,
                    "label": messages.action_label(r, &action.key, &action.label),
                    "confirm": action.confirm,
                    "fields": fields,
                }));
            }
        }
        let scopes: Vec<_> = r
            .scopes
            .iter()
            .map(|s| json!({ "key": s.key, "label": messages.scope_label(r, &s.key, &s.label) }))
            .collect();
        let filters: Vec<_> = r
            .filters
            .iter()
            .map(|f| {
                let choices: Option<Vec<_>> = f.choices.as_ref().map(|all| {
                    all.iter()
                        .map(|c| {
                            let label = messages.option_label(r, &f.key, &c.value, &c.label);
                            json!({ "value": c.value, "label": label })
                        })
                        .collect()
                });
                let label = messages.filter_label(r, &f.key, &f.label);
                json!({ "key": f.key, "label": label, "choices": choices })
            })
            .collect();
        let sections: Vec<_> = r
            .sections
            .iter()
            .map(|s| json!({ "label": messages.section_label(r, &s.label), "tab": s.tab }))
            .collect();
        let update = admin.may(&state, r, Action::Update).await;
        let bulk: Vec<_> = r.bulk_fields().filter(|_| update).collect();
        resources.push(json!({
            "bulk": bulk,
            "name": r.name,
            "label": messages.resource_label(r),
            "group": r.group.as_deref().map(|g| messages.group_label(g)),
            "icon": r.icon,
            "fields": fields,
            "sections": sections,
            "has_many": has_many,
            "actions": actions,
            "scopes": scopes,
            "filters": filters,
            "exportable": r.exportable,
            "sort": { "key": r.starting_sort().0, "descending": r.starting_sort().1 },
            "per_page": r.page_size(),
            "page_sizes": r.page_sizes(),
            "history": state.station.history.is_some(),
            "trash": r.trash.is_some(),
            "can": {
                "create": admin.may(&state, r, Action::Create).await,
                "update": update,
                "delete": admin.may(&state, r, Action::Delete).await,
            },
        }));
    }
    let mut dashboard = false;
    for card in &state.station.cards {
        if card.visible_to(&state.ctx, &admin.pid).await {
            dashboard = true;
            break;
        }
    }
    let mut pages = Vec::new();
    for page in &state.station.pages {
        if page.visible_to(&state.ctx, &admin.pid).await {
            pages.push(json!({
                "key": page.key,
                "label": messages.page_label(&page.key, &page.label),
                "group": page.group.as_deref().map(|g| messages.group_label(g)),
                "icon": page.icon,
            }));
        }
    }
    let search = readable
        .iter()
        .any(|r| r.global_search && r.fields.iter().any(|f| f.searchable));
    Json(json!({
        "title": state.station.title,
        "search": search,
        "pages": pages,
        "resources": resources,
        "dashboard": dashboard,
    }))
}
