//! Who someone is on the server right now. The website needs this, because
//! only requests from Discord itself contain the roles.
use super::Bot;
use anyhow::{anyhow, Result};
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};
use tokio::sync::Mutex;
use twilight_http::error::ErrorType;
use twilight_model::{
    channel::ChannelType,
    guild::{Member, Permissions},
    id::Id,
};
use westmarch_core::guild::Actor;

/// A removed role takes effect after this time at the latest.
const FRESH: Duration = Duration::from_secs(60);
/// Prevents endless growth on large servers.
const MAX_REMEMBERED: usize = 5000;

#[derive(Clone)]
pub struct Person {
    pub name: String,
    pub actor: Actor,
}

/// Role or channel for menus. Channels contain their kind.
pub struct Place {
    pub id: u64,
    pub name: String,
    pub forum: bool,
}

/// `None` stands for people who are not on the server.
#[derive(Default)]
pub struct Members(Mutex<HashMap<u64, (Instant, Option<Person>)>>);

fn unreachable<E>(_: E) -> anyhow::Error {
    anyhow!("Discord is not reachable")
}

fn name(member: &Member) -> String {
    let user = &member.user;
    let own = member.nick.as_ref().or(user.global_name.as_ref());
    own.unwrap_or(&user.name).clone()
}

impl Bot {
    /// Look up a person, at most once per minute.
    ///
    /// NOTE: Without a fresh answer from Discord this fails. Old rights are
    /// never used longer, because the person may have lost them.
    pub async fn person(&self, user: u64) -> Result<Option<Person>> {
        let mut known = self.members.0.lock().await;
        if let Some((time, person)) = known.get(&user) {
            if time.elapsed() < FRESH {
                return Ok(person.clone());
            }
        }
        // Not locked while waiting, so nobody has to wait for someone else.
        drop(known);
        let person = self.ask_for_person(user).await?;
        known = self.members.0.lock().await;
        if known.len() >= MAX_REMEMBERED {
            known.retain(|_, (time, _)| time.elapsed() < FRESH);
        }
        known.insert(user, (Instant::now(), person.clone()));
        Ok(person)
    }

    async fn ask_for_person(&self, user: u64) -> Result<Option<Person>> {
        let Some(id) = Id::new_checked(user) else {
            return Ok(None);
        };
        let member = match self.client.guild_member(self.guild, id).await {
            Ok(answer) => answer.model().await.map_err(unreachable)?,
            Err(error) => {
                return match error.kind() {
                    ErrorType::Response { status, .. } if status.get() == 404 => Ok(None),
                    _ => Err(unreachable(())),
                }
            }
        };
        let server = self.client.guild(self.guild).await.map_err(unreachable)?;
        let server = server.model().await.map_err(unreachable)?;
        // The role with the ID of the server belongs to everyone.
        let is_admin_role = |role: &twilight_model::guild::Role| {
            role.permissions.contains(Permissions::ADMINISTRATOR)
                && (member.roles.contains(&role.id) || role.id == self.guild.cast())
        };
        Ok(Some(Person {
            name: name(&member),
            actor: Actor {
                user,
                admin: server.owner_id == id || server.roles.iter().any(is_admin_role),
                roles: member.roles.iter().map(|role| role.get()).collect(),
            },
        }))
    }

    /// People whose name begins with the text, for menus.
    pub async fn search_people(&self, text: &str) -> Result<Vec<(u64, String)>> {
        let found = self.client.search_guild_members(self.guild, text).limit(25);
        let found = found.await.map_err(unreachable)?;
        let found = found.models().await.map_err(unreachable)?;
        Ok(found
            .iter()
            .filter(|member| !member.user.bot)
            .map(|member| (member.user.id.get(), name(member)))
            .collect())
    }

    pub async fn roles(&self) -> Result<Vec<Place>> {
        let server = self.client.guild(self.guild).await.map_err(unreachable)?;
        let server = server.model().await.map_err(unreachable)?;
        let mut roles = server.roles;
        roles.retain(|role| role.id != self.guild.cast() && !role.managed);
        roles.sort_by_key(|role| std::cmp::Reverse(role.position));
        let place = |role: twilight_model::guild::Role| Place {
            id: role.id.get(),
            name: role.name,
            forum: false,
        };
        Ok(roles.into_iter().map(place).collect())
    }

    /// Text channels and forums.
    pub async fn channels(&self) -> Result<Vec<Place>> {
        let answer = self.client.guild_channels(self.guild).await;
        let channels = answer.map_err(unreachable)?.models().await;
        let mut channels = channels.map_err(unreachable)?;
        channels.retain(|c| matches!(c.kind, ChannelType::GuildText | ChannelType::GuildForum));
        channels.sort_by_key(|channel| channel.position);
        let place = |channel: twilight_model::channel::Channel| Place {
            id: channel.id.get(),
            forum: channel.kind == ChannelType::GuildForum,
            name: channel.name.unwrap_or_default(),
        };
        Ok(channels.into_iter().map(place).collect())
    }
}
