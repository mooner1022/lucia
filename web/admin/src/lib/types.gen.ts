// 만든 파일이다(tools/gen-types.mjs). 손으로 고치지 않는다: 시험 데이터를 다시 만들고 `npm run types`.
// 열거형 값은 string으로만 적힌다. 값의 뜻과 가능한 값은 docs/derived.md와 데몬의 타입을 본다.

import type { Tone } from './types';

/** 화면이 보는 데이터 전체(데몬의 `admin::snapshot::Snapshot`). */
export interface Snapshot {
  access: {
    admin_url: string | null;
    external_blocked: boolean;
    gateway_url: string | null;
    session_external: boolean;
    totp_enabled: boolean;
    totp_pending: Array<string> | null;
  };
  activity: Array<{
    at: string;
    id: number;
    kind: string;
    run_id: unknown;
    summary: string;
    ui: {
      detail: string;
      groups: Array<string>;
      icon: string;
      label: string;
      tone: Tone;
    };
  }>;
  addons: {
    disabled_by_config: boolean;
    install_hint: string;
    items: Array<{
      active: {
        about: string;
        changes: unknown[];
        dir: string;
        hash: string;
        hosts: Array<string>;
        installed_at: string;
        name: string;
        python: string | null;
        reviewed_at: string;
        secrets: Array<string>;
        settings: Array<string>;
        tools: Array<{
          description: string;
          effect: string;
          effect_label: string;
          name: string;
          params: string;
          private: boolean;
        }>;
        version: string;
      } | null;
      auth: string | null;
      auth_at: string | null;
      auth_detail: string;
      enabled: boolean;
      hardening: string | null;
      hardening_ok: boolean;
      id: string;
      last_exit: string | null;
      last_ok: string | null;
      log: Array<string>;
      pid: number | null;
      previous: string | null;
      review: {
        about: string;
        changes: Array<string>;
        dir: string;
        hash: string;
        hosts: Array<string>;
        installed_at: string;
        name: string;
        python: string;
        reviewed_at: unknown;
        secrets: Array<string>;
        settings: Array<string>;
        tools: Array<{
          description: string;
          effect: string;
          effect_label: string;
          name: string;
          params: string;
          private: boolean;
        }>;
        version: string;
      } | null;
      running_version: string | null;
      secrets: Array<{
        about: string;
        label: string;
        name: string;
        present: boolean;
        required: boolean;
      }>;
      settings: Array<{
        about: string;
        default: string;
        kind: string;
        label: string;
        max: number | null;
        min: number | null;
        name: string;
        options: Array<Array<string>>;
        required: boolean;
        value: string;
      }>;
      started_at: string | null;
      state: string;
      state_detail: string | null;
      state_label: string;
      tools: Array<{
        changed: boolean;
        description: string;
        effect: string;
        effect_label: string;
        grade: string;
        grade_label: string;
        grades: Array<Array<string>>;
        name: string;
        private: boolean;
        served: boolean;
        unattended: boolean;
      }>;
    }>;
  };
  alerts: Array<{
    at: string;
    delivered: boolean;
    id: number;
    text: string;
  }>;
  app: {
    fcm_project: string | null;
    fcm_ready: boolean;
    notify_client: string | null;
    push_preview: boolean;
  };
  approval_ttl_hours: number;
  approvals: Array<{
    auto: boolean;
    card_ref: string;
    conversation: string;
    decided_at: unknown;
    expires_at: string;
    id: string;
    kind: string;
    payload: Record<string, unknown>;
    requested_at: string;
    result: string | null;
    run_id: string;
    status: string;
    summary: string;
    ui: {
      pending: boolean;
      status: string;
      tone: Tone;
    };
  }>;
  backup: {
    cron: string;
    enabled: boolean;
    keep_days: number;
    last: string;
    ui: {
      cron_text: string;
    };
  };
  browser: {
    blocked: Array<string>;
    idle_minutes: number;
    recent_blocks: Array<{
      at: string;
      blocked: string;
      host: string;
      port: number;
    }>;
    running: boolean;
    sandbox: string;
    sites: Array<{
      id: string;
      name: string;
      origin: string;
      saved: boolean;
      username: string;
    }>;
  } | null;
  checks: Array<{
    detail: string;
    name: string;
    ok: boolean;
  }>;
  checks_at: string | null;
  clients: Array<[{
    acked_seq: number;
    created_at: string;
    id: string;
    last_seen_at: string | null;
    name: string;
    owner_sender?: string;
    platform?: string;
    push_at: string | null;
    push_platform: string | null;
    revoked_at: string | null;
    role: string;
    scopes: Array<string>;
    ui: {
      android_abilities_text: string | null;
      android_control_text: string | null;
      android_seen_at: string | null;
      android_text: string | null;
      has_android_control: boolean;
      has_app_tools: boolean;
      has_browser_handover: boolean;
      has_group_calls: boolean;
      has_owner_files: boolean;
      has_push_token: boolean;
      has_security_mode: boolean;
      hello_text: string | null;
      identity_warning: string | null;
      ignored: Array<{
        at: string;
        is_owner: boolean;
        reason_label: string;
        room_label: string;
        sender_id: string;
        sender_label: string;
      }>;
      is_android: boolean;
      is_app: boolean;
      is_bridge: boolean;
      is_device: boolean;
      is_notify_target: boolean;
      owner_id: string | null;
      owner_missing_text: string | null;
      platform: string | null;
      role_label: string;
      scope_labels: Array<string>;
    };
  }, boolean]>;
  code_mode: {
    activation: {
      blocked: boolean;
      confirmed: boolean;
      on: boolean;
      reason: string | null;
      requested: boolean;
    };
    background: number;
    choice: boolean | null;
    config: boolean | null;
    programs: Array<{
      background: boolean;
      code: string;
      duration_ms: number | null;
      error: string | null;
      finished_at: string | null;
      hardening: string | null;
      id: string;
      run_id: string;
      started_at: string;
      status: string;
      ui: {
        calls: Array<{
          arg: string;
          decision: string;
          decision_label: string;
          ms: number;
          ok: boolean;
          result_text: string;
          seq: number;
          tone: Tone;
          tool: string;
          tool_label: string;
        }>;
        calls_omitted: number;
        duration_text: string;
        hardening: {
          label: string;
          tone: Tone;
        } | null;
        running: boolean;
        status_label: string;
        tally_text: string;
        tone: Tone;
        value_cut: boolean;
      };
      value: string | null;
      value_chars: number | null;
    }>;
    runtime_error: string | null;
    session_is_code: boolean;
    ui: {
      background_text: string;
      blocked_text: string | null;
      can_disable: boolean;
      can_enable: boolean;
      choice_text: string;
      config_text: string;
      needs_confirm: boolean;
      reason: string | null;
      runtime_text: string | null;
      session_text: string;
      state: string;
      status_label: string;
      tone: Tone;
    };
  };
  compact_at_tokens: number | null;
  daily_cap: number | null;
  dev_allow_hosts: string;
  dev_cost_cap: number | null;
  dev_local_roots: string;
  discord: {
    content_refused: boolean;
    guild_calls: boolean;
    notify: string | null;
    owner: string | null;
    prefix: string | null;
    servers: {
      Err?: string;
      Ok?: Array<{
        admin: boolean;
        id: string;
        name: string;
        owner: boolean;
      }>;
    } | null;
    state: ({
      Connected?: {
        bot: string;
      };
      Stopped?: {
        reason: string;
      };
    } | string);
    token_set: boolean;
    ui: {
      bot: string | null;
      state: string;
      status: string;
      stopped_reason: string | null;
      tone: Tone;
    };
  };
  egress_block: boolean;
  expressions: {
    categories: Array<{
      icon: string;
      id: string;
      label: string;
      sort: number;
    }>;
    emoji: Array<{
      category: string;
      created_at: string;
      description: string;
      file: {
        animated: boolean;
        created_at: string;
        height: number;
        id: string;
        mime: string;
        size: number;
        unlisted_at: unknown;
        width: number;
      };
      id: string;
      kind: string;
      label: string;
      name: string;
      origin: string;
      tags: Array<string>;
      ui: {
        origin_label: string;
        size_text: string;
      };
      updated_at: string;
    }>;
    stickers: Array<{
      category: string;
      created_at: string;
      description: string;
      file: {
        animated: boolean;
        created_at: string;
        height: number;
        id: string;
        mime: string;
        size: number;
        unlisted_at: unknown;
        width: number;
      };
      id: string;
      kind: string;
      label: string;
      name: string;
      origin: string;
      tags: Array<string>;
      ui: {
        origin_label: string;
        size_text: string;
      };
      updated_at: string;
    }>;
    version: string;
  } | null;
  followups_closed: Array<{
    closed_at: string;
    conversation: unknown;
    created_at: string;
    detail: string;
    due_at: string;
    id: string;
    origin: string;
    result: string | null;
    run_id: unknown;
    status: string;
    task: string;
    ui: {
      origin_label: string;
      status_label: string;
      tone: Tone;
      uses_browser: boolean;
    };
  }>;
  followups_open: Array<{
    closed_at: unknown;
    conversation: unknown;
    created_at: string;
    detail: string;
    due_at: string;
    id: string;
    origin: string;
    result: unknown;
    run_id: unknown;
    status: string;
    task: string;
    ui: {
      origin_label: string;
      status_label: string;
      tone: Tone;
      uses_browser: boolean;
    };
  }>;
  gateway_binds: Array<string>;
  goals: Array<{
    children: Array<{
      by_review: boolean;
      child: string;
      goal: string;
      kind: string;
    }>;
    goal: {
      closed_at: string | null;
      conversation: unknown;
      created_at: string;
      deadline: string | null;
      id: string;
      interests: string;
      next_review_at: string | null;
      purpose: string;
      review_every_hours: number;
      status: string;
      success: string;
      title: string;
      updated_at: string;
    };
    log: Array<{
      at: string;
      kind: string;
      text: string;
    }>;
    ui: {
      open: boolean;
      status_label: string;
    };
  }>;
  google: {
    account: string | null;
    connected: boolean;
    consent_minutes_left: number | null;
    has_client: boolean;
    scopes: string | null;
    sources: Array<{
      label: string;
      state: {
        baseline_at: string;
        checked_at: string;
        cursor: string;
        last_error: string | null;
        source: string;
      } | null;
    }>;
    ui: {
      has_calendar_write: boolean;
      has_gmail_send: boolean;
      scopes: Array<{
        granted: boolean;
        label: string;
      }>;
      status: string;
      tone: Tone;
    };
  };
  images: {
    daily_cap: number;
    key_set: boolean;
    recent: Array<{
      background: string;
      cost_usd: number;
      created_at: string;
      error: string | null;
      file_id: unknown;
      finished_at: string;
      id: string;
      input_tokens: number;
      inputs: number;
      model: string;
      output_tokens: number;
      prompt: string;
      quality: string;
      run_id: unknown;
      size: string;
      status: string;
      ui: {
        label: string;
        tone: Tone;
      };
    }>;
    today_usd: number;
  };
  keep_days: number | null;
  kept_files: Array<{
    file: {
      conversation: unknown;
      created_at: string;
      direction: string;
      id: string;
      kind: string;
      mime: string;
      name: string;
      rel_path: string;
      run_id: unknown;
      sha256: string;
      size: number;
    };
    kept_at: string;
    note: string;
    title: string;
    ui: {
      direction_label: string;
      kind_label: string;
      size_text: string;
    };
  }>;
  last_backup: {
    at: string;
    ok: boolean;
    text: string;
  } | null;
  last_briefing: {
    at: string;
    ok: boolean;
    text: string;
  } | null;
  last_compact: {
    at: string;
    ok: boolean;
    text: string;
  } | null;
  last_precheck: {
    at: string;
    ok: boolean;
    text: string;
  } | null;
  last_remember: {
    at: string;
    ok: boolean;
    text: string;
  } | null;
  memories: Array<{
    body: string;
    created_at: string;
    revision: number;
    section: string;
    slug: string;
    summary: string;
    title: string;
    ui: {
      section_key: string;
      section_label: string;
    };
    updated_at: string;
  }>;
  notice_rules: Array<{
    created_at: string;
    key: string;
    label: string;
    rule: string;
    ui: {
      rule_label: string;
    };
  }>;
  now: string;
  nudges: Array<{
    created_at: string;
    due_at: string;
    goal: unknown;
    id: string;
    note: string;
    stage: number;
    status: string;
    title: string;
    ui: {
      stage_label: string;
    };
  }>;
  profile: {
    avatar: {
      by: string;
      height: number;
      id: string;
      mime: string;
      set_at: string;
      size: number;
      ui: {
        by_label: string;
        facts: string;
      };
      width: number;
    } | null;
    name: string;
    name_set: boolean;
  };
  quiet_busy: number;
  quiet_calendar: boolean;
  quiet_except: string;
  quiet_hours: string | null;
  rotate_tokens: number;
  routine_wakes: string | null;
  routines: Array<{
    next: string;
    routine: {
      conversation: unknown;
      created_at: string;
      failures: number;
      id: string;
      input: Record<string, unknown>;
      last_ok: boolean;
      last_run_at: string;
      last_text: string;
      name: string;
      next_at: unknown;
      runs: number;
      script: string | null;
      status: string;
      task: string;
      tools: Array<string>;
      trigger: {
        Change?: string;
        Cron?: string;
        Every?: {
          minutes: number;
          window: string;
        };
      };
      until: unknown;
      updated_at: string;
      wakes: number;
    };
    runs: Array<{
      at: string;
      ok: boolean;
      text: string;
      woke: boolean;
    }>;
    ui: {
      can_pause: boolean;
      can_run: boolean;
      resume_label: string | null;
      status_label: string;
      tone: Tone;
      trigger_label: string;
    };
  }>;
  schedules: Array<{
    action: string;
    enabled: boolean;
    id: string;
    kind: string;
    last_fired_at: string | null;
    max_delay_secs: number;
    next_due_at: string;
    payload: Record<string, unknown>;
    spec: string;
    timezone: string;
    ui: {
      cron_text: string;
      label: string;
    };
  }>;
  scripts_sandbox: string | null;
  security_mode: string;
  session: {
    cost_total_usd: number;
    created_at: string;
    id: string;
    last_compacted_at: unknown;
    last_context_tokens: number;
    last_used_at: string;
    role: string;
    runs_since_compact: number;
    sandbox: string;
    started: boolean;
    status: string;
    ui: {
      short_id: string;
    };
  } | null;
  setup: {
    complete: boolean;
    config_path: string | null;
    dismissed: boolean;
    env: Array<{
      command: string | null;
      detail: string;
      key: string;
      label: string;
      tone: Tone;
    }>;
    steps: Array<{
      icon: string;
      key: string;
      state: string;
      state_label: string;
      summary: string;
      title: string;
      tone: Tone;
    }>;
  };
  signals: {
    classify_daily: number;
    classify_used: number;
    consistency: boolean;
    enabled: boolean;
    evening: boolean;
    interests: string;
    mail_digest: boolean;
    poll_minutes: number;
    recent: Array<{
      decided_at: unknown;
      id: number;
      interest: string | null;
      key: string;
      payload: Record<string, unknown>;
      reason: string | null;
      received_at: string;
      source: string;
      summary: string;
      ui: {
        verdict_label: string;
      };
      verdict: string | null;
      woke_at: unknown;
    }>;
    wake_daily: number;
    wake_used: number;
    weekly: boolean;
  };
  site_grants: Array<{
    actions: boolean;
    created_at: string;
    expires_at: string | null;
    host: string;
    id: string;
    last_used_at: string;
    login: boolean;
    origin: string;
    purpose: string;
    revoked_at: string | null;
    ui: {
      active: boolean;
      origin_label: string;
      scope_text: string;
    };
    uses: number;
  }>;
  task_channel: string | null;
  tasks_closed: Array<{
    base: unknown;
    brief: string;
    closed_at: string;
    conversation: unknown;
    created_at: string;
    id: string;
    initiator: string;
    kind: string;
    repo: unknown;
    result: string;
    run_id: unknown;
    sandbox: unknown;
    session_id: unknown;
    source: string;
    status: string;
    thread: boolean;
    title: string;
    ui: {
      status_label: string;
      tone: Tone;
    };
    updated_at: string;
  }>;
  tasks_open: Array<{
    base: unknown;
    brief: string;
    closed_at: unknown;
    conversation: unknown;
    created_at: string;
    id: string;
    initiator: string;
    kind: string;
    repo: unknown;
    result: string;
    run_id: unknown;
    sandbox: unknown;
    session_id: unknown;
    source: string;
    status: string;
    thread: boolean;
    title: string;
    ui: {
      status_label: string;
      tone: Tone;
    };
    updated_at: string;
  }>;
  today: {
    cache_tokens: number;
    cost_usd: number;
    input_tokens: number;
    model_runs: number;
    output_tokens: number;
    runs: number;
  };
  tz: string;
  ui: {
    browser_watches: number;
    kept_files_total_text: string;
    memory_bytes: number;
    security_mode: string;
  };
  watch_now_daily: number;
  watches: Array<(Array<{
    baseline_at?: string;
    changes_in_row?: number;
    checked_at?: string;
    created_at?: string;
    cursor?: string;
    end_text?: string;
    exclude_words?: string;
    failures?: number;
    fetcher?: string;
    id?: string;
    include_words?: string;
    interval_minutes?: number;
    item_pattern?: string;
    last_error?: string | null;
    mode?: string;
    notify?: string;
    paused_reason?: string;
    run_id?: unknown;
    sent_count?: number;
    sent_day?: string;
    source?: string;
    start_text?: string;
    status?: string;
    ui?: {
      can_pause: boolean;
      can_resume: boolean;
      editable: boolean;
      interval_min: number;
      is_items: boolean;
      notify_label: string;
      status_label: string;
      tone: Tone;
      uses_browser: boolean;
      via_label: string;
    };
    updated_at?: string;
    url?: string;
    what?: string;
  }> | [{
    changes_in_row: number;
    created_at: string;
    end_text: string;
    exclude_words: string;
    failures: number;
    fetcher: string;
    id: string;
    include_words: string;
    interval_minutes: number;
    item_pattern: string;
    mode: string;
    notify: string;
    paused_reason: string;
    run_id: unknown;
    sent_count: number;
    sent_day: string;
    start_text: string;
    status: string;
    ui: {
      can_pause: boolean;
      can_resume: boolean;
      editable: boolean;
      interval_min: number;
      is_items: boolean;
      notify_label: string;
      status_label: string;
      tone: Tone;
      uses_browser: boolean;
      via_label: string;
    };
    updated_at: string;
    url: string;
    what: string;
  }, unknown])>;
  week: {
    cache_tokens: number;
    cost_usd: number;
    input_tokens: number;
    model_runs: number;
    output_tokens: number;
    runs: number;
  };
  weekly_cap: number | null;
}

/** 화면이 쓰는 상수와 이름표(`admin::derive::consts`). */
export interface Consts {
  activity_filters: Array<{
    key: string;
    label: string;
  }>;
  browser: {
    handover_keys: Array<{
      key: string;
      label: string;
    }>;
    handover_max_secs: number;
  };
  code_mode: {
    confirm_question: string;
    points: Array<string>;
  };
  dev: {
    default_cost_cap_usd: number;
  };
  expressions: {
    keep_days: number;
    kinds: Array<{
      key: string;
      label: string;
      max_bytes: number;
      max_count: number;
    }>;
    max_categories: number;
  };
  gateway: {
    all_apps: string;
    app_role: string;
    bridge_scopes: Array<{
      key: string;
      label: string;
    }>;
    device_scopes: Array<{
      key: string;
      label: string;
    }>;
    issue_roles: Array<{
      help: string;
      key: string;
      label: string;
    }>;
    roles: Array<{
      key: string;
      label: string;
    }>;
    scope_android_control: string | null;
    scope_app_tools: string | null;
    scope_browser_handover: string | null;
    scope_group_calls: string | null;
    scope_owner_files: string | null;
    scope_security_mode: string | null;
    scopes: Array<{
      key: string;
      label: string;
    }>;
  };
  images: {
    default_daily_usd: number;
  };
  memory: {
    sections: Array<{
      key: string;
      label: string;
    }>;
  };
  pages: Array<{
    key: string;
    label: string;
    nav_label: string;
    path: string;
    tab_label: string;
  }>;
  profile: {
    avatar_rules: string;
    default_name: string;
    name_max_chars: number;
  };
  routines: {
    daily_wakes_max: number;
    daily_wakes_range: Array<number>;
  };
  security: {
    modes: Array<{
      icon: string;
      items: Array<string>;
      keeps: Array<string>;
      key: string;
      label: string;
      summary: string;
    }>;
  };
  settings_tabs: Array<string>;
  signals: {
    daily_range: Array<number>;
    poll_minutes_range: Array<number>;
  };
  watch: {
    browser_fetcher: string;
    fetchers: Array<{
      key: string;
      label: string;
    }>;
    host_gap_minutes: number;
    interval_max: number;
    interval_min: {
      items: number;
      region: number;
    };
    notify: Array<{
      key: string;
      label: string;
    }>;
    now_daily_range: Array<number>;
  };
  wrapup: {
    keep_days_range: Array<number>;
  };
}

/** `extra`: activity */
export interface ExtraActivity {
  filter: string;
}

/** `extra`: browser_handover */
export interface ExtraBrowserHandover {
  auto: boolean;
  available: boolean;
  left_secs: number | null;
  refresh: number | null;
  tab: string | null;
  tabs: Array<{
    id: string;
    title: string;
    url: string;
  }>;
  view: string;
}

/** `extra`: browser_sites */
export interface ExtraBrowserSites {
  view: string;
}

/** `extra`: character_edit */
export interface ExtraCharacterEdit {
  content: string | null;
  content_bytes: number | null;
  error: string | null;
  fingerprint: string | null;
  history: Array<{
    at: string;
    content: string;
    id: number;
    note: string;
    ui: {
      bytes: number;
    };
  }>;
  max_bytes: number;
  model: {
    change_note: string;
    choices: Array<{
      about: string;
      key: string;
      label: string;
    }>;
    config_default: string;
    label: string;
    picked: string | null;
  };
  pace: string;
  paces: Array<{
    key: string;
    label: string;
  }>;
  path: string | null;
  view: string;
}

/** `extra`: character_revision */
export interface ExtraCharacterRevision {
  is_current: boolean;
  revision: {
    at: string;
    content: string;
    id: number;
    note: string;
  };
  view: string;
}

/** `extra`: character_revision_missing */
export interface ExtraCharacterRevisionMissing {
  view: string;
}

/** `extra`: memory_entry */
export interface ExtraMemoryEntry {
  entry: {
    body: string;
    created_at: string;
    revision: number;
    section: string;
    slug: string;
    summary: string;
    title: string;
    ui: {
      section_key: string;
      section_label: string;
    };
    updated_at: string;
  };
  history: Array<{
    action: string;
    at: string;
    author: string;
    body: string;
    id: number;
    reason: string;
    run_id: string | null;
    section: string;
    slug: string;
    summary: string;
    title: string;
    ui: {
      author_label: string;
      deleted: boolean;
      origin: string;
    };
  }>;
  view: string;
}

/** `extra`: memory_list */
export interface ExtraMemoryList {
  query: string;
  view: string;
}

/** `extra`: memory_missing */
export interface ExtraMemoryMissing {
  view: string;
}

/** `extra`: skills_detail */
export interface ExtraSkillsDetail {
  revisions: Array<{
    at: string;
    author: string;
    body: string;
    reason: string;
    revision: number;
    script: string | null;
    ui: {
      author_label: string;
    };
  }>;
  skill: {
    created_at: string;
    description: string;
    footprint: {
      hosts: Array<string>;
      tools: Array<string>;
    };
    last_used_at: unknown;
    pinned: boolean;
    revision: number;
    script_tools: Array<string>;
    slug: string;
    source: string;
    status: string;
    successes: number;
    task_id: unknown;
    title: string;
    ui: {
      can_approve: boolean;
      can_restore: boolean;
      footprint: string;
      source_label: string;
      status_label: string;
      tone: Tone;
      usable: boolean;
    };
    updated_at: string;
    uses: number;
  };
  view: string;
}

/** `extra`: skills_list */
export interface ExtraSkillsList {
  skills: Array<{
    created_at: string;
    description: string;
    footprint: {
      hosts: Array<string>;
      tools: Array<string>;
    };
    last_used_at: unknown;
    pinned: boolean;
    revision: number;
    script_tools: Array<string> | null;
    slug: string;
    source: string;
    status: string;
    successes: number;
    task_id: string | null;
    title: string;
    ui: {
      can_approve: boolean;
      can_restore: boolean;
      footprint: string;
      source_label: string;
      status_label: string;
      tone: Tone;
      usable: boolean;
    };
    updated_at: string;
    uses: number;
  }>;
  view: string;
}

/** `extra`: thinking_thinking */
export interface ExtraThinkingThinking {
  closed: Array<{
    closable: boolean;
    discardable: boolean;
    expires: string | null;
    id: string;
    kind: string;
    kind_label: string;
    links: Array<string>;
    review: string | null;
    score: number | null;
    source_kind: string;
    source_label: string;
    starts: string | null;
    status: string;
    status_label: string;
    summary: string;
    tainted: boolean;
    thoughts: Array<number>;
    updated: string;
  }>;
  criteria: Array<{
    key: string;
    label: string;
  }>;
  kinds: Array<{
    items: Array<{
      closable: boolean;
      discardable: boolean;
      expires: string | null;
      id: string;
      kind: string;
      kind_label: string;
      links: Array<string>;
      review: string | null;
      score: number | null;
      source_kind: string;
      source_label: string;
      starts: string | null;
      status: string;
      status_label: string;
      summary: string;
      tainted: boolean;
      thoughts: Array<number>;
      updated: string;
    }>;
    kind: string;
    label: string;
  }>;
  labels: Array<{
    label: string;
    value: string;
  }>;
  limits: {
    daily_calls: Array<number>;
    daily_cost_usd: Array<number>;
    daily_dos: Array<number>;
    daily_says: Array<number>;
    interval_minutes: Array<number>;
    theta: Array<number>;
    weight: Array<number>;
  };
  live_note: string;
  mode: string;
  mode_label: string;
  modes: Array<{
    label: string;
    value: string;
  }>;
  now: string;
  open_count: number;
  params: {
    daily_calls: number;
    daily_cost_usd: number | null;
    daily_dos: number;
    daily_says: number;
    idle_prep: boolean;
    interval_minutes: number;
    mode: string;
    pickup: boolean;
    replace_signals: boolean;
    theta_hold: number;
    theta_say: number;
    theta_urgent: number;
    w_effect: number;
    w_gap: number;
    w_relevance: number;
    w_urgency: number;
  };
  prepared: {
    date: string;
    text: string;
  } | null;
  replay: {
    changed: number;
    disagree_after: number;
    disagree_before: number;
    labeled: number;
    params: {
      daily_calls: number;
      daily_cost_usd: number;
      daily_dos: number;
      daily_says: number;
      idle_prep: boolean;
      interval_minutes: number;
      mode: string;
      pickup: boolean;
      replace_signals: boolean;
      theta_hold: number;
      theta_say: number;
      theta_urgent: number;
      w_effect: number;
      w_gap: number;
      w_relevance: number;
      w_urgency: number;
    };
    rows: Array<{
      after: string;
      after_label: string;
      at: string;
      before: string;
      before_label: string;
      id: number;
      label_text: string | null;
      score_after: number;
      score_before: number;
      text: string;
    }>;
    total: number;
  } | null;
  signals: {
    discord_presence: boolean;
    gateway: boolean;
    pc_label: string;
    presence: {
      at: string;
      game: string;
      status: string;
      status_label: string;
    } | null;
    presence_note: string;
    presence_refused: boolean;
    presence_refused_text: string | null;
    zone_label: string | null;
  };
  thoughts: Array<{
    at: string;
    bonus: number;
    calls: number;
    candidates: Array<{
      action: string | null;
      action_label: string | null;
      evaluated: boolean;
      rank: number | null;
      said_before: boolean;
      score: number | null;
      scores: Array<{
        hold: string | null;
        key: string;
        label: string;
        say: string | null;
        score: number | null;
      }>;
      stimulus: Array<string>;
      text: string;
    }>;
    cost_usd: number;
    decision: string;
    decision_label: string;
    decision_reason: string;
    decision_tone: string;
    deliver_label: string | null;
    delivered_at: string | null;
    delivery: string | null;
    delivery_label: string;
    delivery_note: string | null;
    diff: string;
    id: number;
    items: Array<string>;
    label: string | null;
    label_text: string | null;
    level_label: string | null;
    mode: string;
    reason_texts: Array<string>;
    reasons: Array<string>;
    score: number | null;
    user_state: string;
    user_state_label: string;
  }>;
  today: {
    calls: number;
    capped: boolean;
    cost_usd: number;
    ticks: number;
  };
  user_state: {
    label: string;
    state: string;
  };
  view: string;
}
