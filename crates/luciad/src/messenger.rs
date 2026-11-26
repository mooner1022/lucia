//! 메신저와 상관없는 설정과 이름(결정 0072).
//!
//! Discord뿐 아니라 다른 메신저(다리로 잇는 카카오톡 등)의 단체방에서도 같은 머리말로 Lucia를 부른다.
//! 플랫폼 이름을 사람이 읽는 이름으로 바꾸는 일도 여기서 한다.

use lucia_store::{Store, keys};

/// 모든 메신저 공통 머리말. `messenger.prefix`가 없으면 예전 `discord.prefix`를 읽는다(읽기만 한다. 관리 페이지에서
/// 저장하면 예전 키는 지워진다). 둘 다 없으면 멘션·답장으로만 부른다.
///
/// 새 키가 있으면 그 값이 예전 키보다 앞선다. 새 키를 지운(빈 값으로 저장한) 뒤에는 예전 키도 같이 지워지므로
/// 되살아나지 않는다.
pub fn prefix(store: &Store) -> Option<String> {
    store
        .setting(keys::MESSENGER_PREFIX)
        .ok()
        .flatten()
        .or_else(|| store.setting(keys::DISCORD_PREFIX).ok().flatten())
}

/// 플랫폼 이름을 사용자에게 보이는 이름으로. 모르는 플랫폼은 이름 그대로다.
pub fn platform_label(platform: &str) -> String {
    match platform {
        lucia_channel::discord::PLATFORM => "Discord".to_owned(),
        crate::gateway::PLATFORM => "Lucia 앱".to_owned(),
        other => other.to_owned(),
    }
}

/// 플랫폼 이름을 사용자에게 보이는 이름으로. 브리지가 쓰는 플랫폼이면 그 브리지의 이름(예: 카카오톡)이다.
pub fn platform_label_in(store: &Store, platform: &str) -> String {
    // 이 두 이름은 브리지가 쓸 수 없다(예약된 이름). 저장소를 묻지 않는다.
    if platform == lucia_channel::discord::PLATFORM || platform == crate::gateway::PLATFORM {
        return platform_label(platform);
    }
    crate::gateway::bridge_of_platform(store, platform)
        .map_or_else(|| platform_label(platform), |b| b.name)
}

/// 이 대화가 보낸 사람을 이름으로만 아는 메신저 브리지의 대화인가(결정 0072). 브리지가 `identity: "stable"`이라고
/// 알리지 않았으면(알린 적이 없어도) 그렇게 본다. 브리지 대화가 아니면 `false`.
pub fn weak_identity(store: &Store, conversation: &str) -> bool {
    crate::gateway::bridge_of(store, conversation).is_some_and(|b| {
        !crate::gateway::stored_hello(store, &b.id).is_some_and(|h| h.stable_identity)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;

    #[test]
    fn prefix_reads_the_new_key_then_falls_back_to_the_old_one() {
        let store = Store::open_in_memory().unwrap();
        let now = Utc::now();
        // 둘 다 없다.
        assert_eq!(prefix(&store), None);
        // 예전 키만 있다: 읽는다.
        store
            .set_setting(keys::DISCORD_PREFIX, "!예전", now)
            .unwrap();
        assert_eq!(prefix(&store).as_deref(), Some("!예전"));
        // 새 키가 있으면 새 키가 앞선다.
        store
            .set_setting(keys::MESSENGER_PREFIX, "!루시아", now)
            .unwrap();
        assert_eq!(prefix(&store).as_deref(), Some("!루시아"));
        // 새 키를 지우면 예전 키로 돌아간다(저장 화면은 예전 키도 같이 지운다).
        store.delete_setting(keys::MESSENGER_PREFIX).unwrap();
        assert_eq!(prefix(&store).as_deref(), Some("!예전"));
        store.delete_setting(keys::DISCORD_PREFIX).unwrap();
        assert_eq!(prefix(&store), None);
    }

    #[test]
    fn platform_labels_are_readable() {
        assert_eq!(platform_label("discord"), "Discord");
        assert_eq!(platform_label("app"), "Lucia 앱");
        assert_eq!(platform_label("kakao"), "kakao");
    }
}
