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
      money_daily_max: number;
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
        autonomous: boolean;
        autonomy_held: boolean;
        autonomy_paused: boolean;
        can_autonomous: boolean;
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
  agents_attention: Array<{
    id: string;
    name: string;
    reason: string;
  }>;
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
  archived_memories: Array<{
    archived_at: string;
    body: string;
    created_at: string;
    revision: number;
    section: string;
    slug: string;
    summary: string;
    title: string;
    ui: {
      archived: boolean;
      section_key: string;
      section_label: string;
    };
    updated_at: string;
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
      approval_left: number | null;
      builtin: boolean;
      factors: {
        factors: Array<string>;
        mail_sender: string;
        totp: boolean;
      };
      id: string;
      label: string;
      last_login_at: string | null;
      login_host: string;
      marked: boolean;
      name: string;
      origin: string;
      realm: Array<string>;
      realm_domain: string | null;
      recipe: {
        approved_at: string;
        fail_count: number;
        last_fail_at: string | null;
        last_fail_note: string;
        last_ok_at: string | null;
        lines: Array<string>;
        source: string;
        state: string;
      } | null;
      saved: boolean;
      state: string;
      state_at: string;
      state_note: string;
      username: string | null;
      via: string | null;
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
      kind: string;
      next_review_at: string | null;
      overrides: string;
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
      kind_label: string;
      open: boolean;
      status_label: string;
      zone: boolean;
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
  hub: {
    agents: number;
    asks_pending: number;
    autonomy_cap: number | null;
    autonomy_paused: boolean;
    autonomy_spent: number;
    dream_waiting: number;
    lessons_active: number;
    rooms_open: number;
    skills: number;
    suggestions_open: number;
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
    archived_at: unknown;
    body: string;
    created_at: string;
    revision: number;
    section: string;
    slug: string;
    summary: string;
    title: string;
    ui: {
      archived: boolean;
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
    agent: string;
    base: unknown;
    brief: string;
    cause: string;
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
    tainted: boolean;
    thread: boolean;
    title: string;
    ui: {
      agent_name: string | null;
      room_href: string | null;
      status_label: string;
      tone: Tone;
    };
    updated_at: string;
  }>;
  tasks_open: Array<{
    agent: string;
    base: unknown;
    brief: string;
    cause: string;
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
    tainted: boolean;
    thread: boolean;
    title: string;
    ui: {
      agent_name: string | null;
      room_href: string | null;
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
  categories: Array<{
    icon: string;
    key: string;
    label: string;
    path: string;
    tabs: Array<{
      icon: string;
      key: string;
      label: string;
      object: string | null;
      overview: boolean;
      page: string;
      path: string;
    }>;
  }>;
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

/** `extra`: agents_detail */
export interface ExtraAgentsDetail {
  actions: {
    can_check: boolean;
    can_delete: boolean;
    can_disable: boolean;
    can_enable: boolean;
    can_greet: boolean;
    delete_block: string | null;
    delete_confirm: string;
    delete_note: string;
    greet_block: string | null;
    greet_note: string;
  };
  agent: {
    avatar: {
      height: number;
      set_at: string;
      size: number;
      width: number;
    } | null;
    avatar_url: string | null;
    created_at: string;
    daily_budget_usd: number | null;
    data_boundary: string;
    data_boundary_label: string;
    effort: string;
    effort_label: string;
    harness: string;
    harness_label: string;
    harness_version: string | null;
    id: string;
    intro: {
      brief_hints: string;
      one_line: string;
      specialty: string;
      strengths: string;
      weaknesses: string;
    };
    isolation: string;
    isolation_label: string;
    max_grade: string;
    max_grade_label: string;
    memory_mib: number | null;
    model: string;
    model_label: string;
    name: string;
    provider_label: string;
    rank: string;
    rank_label: string;
    room_budget_usd: number;
    run_timeout_secs: number;
    sandbox: string | null;
    spend_today_usd: number;
    status: string;
    status_label: string;
    status_reason: string | null;
    status_tone: string;
    tools: Array<{
      about: string;
      label: string;
      on: boolean;
      value: string;
    }>;
    updated_at: string;
  };
  avatar_rules: string;
  character: {
    content: string | null;
    content_bytes: number | null;
    error: string | null;
    fingerprint: string | null;
    history: Array<{
      at: string;
      href: string;
      id: number;
      note: string;
      ui: {
        bytes: number;
      };
    }>;
    max_bytes: number;
    safety_missing: boolean;
  };
  check: {
    at: string | null;
    lines: Array<{
      detail: string;
      name: string;
      ok: boolean;
    }>;
    live: {
      at: string;
      cost_usd: number;
      ok: boolean;
      text: string;
    } | null;
    ok: boolean | null;
  };
  options: {
    grades: Array<{
      about: string;
      label: string;
      value: string;
    }>;
    harnesses: Array<{
      builtin_note: string;
      cost_note: string;
      data_boundaries: Array<{
        about: string;
        label: string;
        value: string;
      }>;
      efforts: Array<{
        label: string;
        value: string;
      }>;
      isolation_note: string;
      label: string;
      models: Array<{
        about: string;
        label: string;
        value: string;
      }>;
      own_isolation: boolean;
      provider: string;
      provider_label: string;
      same_provider: boolean;
      tools_note: string;
      value: string;
    }>;
    id_rule: string;
    isolations: Array<{
      about: string;
      label: string;
      value: string;
    }>;
    limits: {
      daily_budget_usd: {
        default: unknown;
        max: number;
        min: number;
      };
      room_budget_usd: {
        default: number;
        max: number;
        min: number;
      };
      run_timeout_secs: {
        default: number;
        max: number;
        min: number;
      };
    };
    memory_mib: {
      default: number;
      max: number;
      min: number;
    };
    name_rule: string;
    ranks: Array<{
      about: string;
      label: string;
      value: string;
    }>;
    tools: Array<{
      about: string;
      label: string;
      value: string;
    }>;
    tools_always: string;
  };
  record: {
    assigned: number;
    avg_cost_usd: number | null;
    avg_secs: number | null;
    closed: number;
    done: number;
    done_ratio: number | null;
    done_ratio_label: string;
    empty: boolean;
    last_failure: {
      at: string;
      reason: string;
      title: string;
    } | null;
    open: number;
  };
  rooms: {
    all_href: string;
    open_count: number;
    recent: Array<{
      agent: {
        avatar_url: string | null;
        href: string;
        icon: string;
        id: string;
        kind: string;
        name: string;
        rank_label: string;
      };
      budget_usd: number;
      closed_at: string | null;
      cost_usd: number;
      created_at: string;
      href: string;
      id: string;
      kind: string;
      kind_label: string;
      last: {
        at: string;
        kind_label: string;
        sender_name: string;
        text: string;
      };
      open: boolean;
      root: string;
      root_label: string;
      status: string;
      status_label: string;
      status_note: string | null;
      status_tone: string;
      tainted: boolean;
      task: {
        href: string;
        id: string;
        status_label: string;
        title: string;
      } | null;
      title: string;
      turns: number;
      turns_max: number;
      updated_at: string;
    }>;
  };
  urls: {
    avatar: string;
    avatar_remove: string;
    character: string;
    check: string;
    delete: string;
    disable: string;
    enable: string;
    greet: string;
    harness: string;
    intro: string;
    limits: string;
    permissions: string;
    profile: string;
  };
  view: string;
}

/** `extra`: agents_list */
export interface ExtraAgentsList {
  agents: Array<{
    avatar_url: string | null;
    effort_label: string | null;
    harness: string;
    harness_label: string;
    href: string;
    id: string;
    isolation: string;
    isolation_label: string;
    model_label: string;
    name: string;
    one_line: string;
    rank: string;
    rank_label: string;
    sandbox: string | null;
    spend_today_usd: number;
    status: string;
    status_label: string;
    status_reason: string | null;
    status_tone: string;
  }>;
  can_create: boolean;
  count: number;
  create_block: string | null;
  create_href: string;
  lucia: {
    avatar_url: string | null;
    links: Array<{
      href: string;
      label: string;
    }>;
    model_label: string;
    name: string;
    one_line: string;
    rank_label: string;
  };
  max: number;
  view: string;
}

/** `extra`: agents_missing */
export interface ExtraAgentsMissing {
  back: string | null;
  id: string;
  view: string;
}

/** `extra`: agents_new */
export interface ExtraAgentsNew {
  action: string;
  can_create: boolean;
  character_max_bytes: number;
  create_block: string | null;
  creating_note: string;
  form: {
    brief_hints: string;
    character: string;
    daily_budget_usd: unknown;
    data_boundary: string;
    effort: string;
    harness: string;
    id: string;
    isolation: string;
    max_grade: string;
    memory_mib: number;
    model: string;
    name: string;
    one_line: string;
    rank: string;
    room_budget_usd: number;
    run_timeout_secs: number;
    specialty: string;
    strengths: string;
    tools: unknown[];
    weaknesses: string;
  };
  options: {
    grades: Array<{
      about: string;
      label: string;
      value: string;
    }>;
    harnesses: Array<{
      builtin_note: string;
      cost_note: string;
      data_boundaries: Array<{
        about: string;
        label: string;
        value: string;
      }>;
      efforts: Array<{
        label: string;
        value: string;
      }>;
      isolation_note: string;
      label: string;
      models: Array<{
        about: string;
        label: string;
        value: string;
      }>;
      own_isolation: boolean;
      provider: string;
      provider_label: string;
      same_provider: boolean;
      tools_note: string;
      value: string;
    }>;
    id_rule: string;
    isolations: Array<{
      about: string;
      label: string;
      value: string;
    }>;
    limits: {
      daily_budget_usd: {
        default: unknown;
        max: number;
        min: number;
      };
      room_budget_usd: {
        default: number;
        max: number;
        min: number;
      };
      run_timeout_secs: {
        default: number;
        max: number;
        min: number;
      };
    };
    memory_mib: {
      default: number;
      max: number;
      min: number;
    };
    name_rule: string;
    ranks: Array<{
      about: string;
      label: string;
      value: string;
    }>;
    tools: Array<{
      about: string;
      label: string;
      value: string;
    }>;
    tools_always: string;
  };
  safety_heading: string;
  view: string;
}

/** `extra`: agents_revision */
export interface ExtraAgentsRevision {
  agent: {
    href: string;
    id: string;
    name: string;
  };
  is_current: boolean;
  restore_url: string;
  revision: {
    at: string;
    content: string;
    id: number;
    note: string;
  };
  view: string;
}

/** `extra`: agents_revision_missing */
export interface ExtraAgentsRevisionMissing {
  agent: {
    href: string;
    id: string;
    name: string;
  };
  view: string;
}

/** `extra`: autonomy_autonomy */
export interface ExtraAutonomyAutonomy {
  agenda: {
    closed: Array<{
      closed: string;
      id: string;
      status_label: string;
      title: string;
    }>;
    count: number;
    limit: number;
    open: Array<{
      can_down: boolean;
      can_up: boolean;
      id: string;
      links: Array<string>;
      next_step: string;
      note: string;
      origin_label: string;
      review: string;
      status: string;
      status_label: string;
      status_tone: string;
      tainted: boolean;
      title: string;
      updated: string;
      wake: Array<string>;
      why: string;
    }>;
  };
  asks: {
    deferred_count: number;
    form: {
      per_day: string;
      per_day_help: string;
      per_day_max: number;
      per_day_min: number;
      per_run: string;
      per_run_help: string;
      per_run_max: number;
      per_run_min: number;
    };
    left: boolean;
    pending: Array<{
      always: boolean;
      always_label: string;
      always_note: string;
      at: string;
      cause: string;
      deny_label: string;
      expires: string;
      id: string;
      kind_label: string;
      once_label: string;
      state: string;
      state_label: string;
      state_tone: string;
      summary: string;
      tainted: boolean;
      tainted_note: string;
      what: string;
    }>;
    per_day: number;
    per_run: number;
    refusal_days: number;
    refusals: Array<{
      active: boolean;
      at: string;
      can_clear: boolean;
      id: number;
      state_label: string;
      summary: string;
      tool: string;
      until: string;
      what: string;
    }>;
    today: number;
    today_label: string;
  };
  bounds: Array<{
    action: string;
    always: string;
    area: string;
    balanced: string;
    choices: Array<{
      id: string;
      label: string;
      selected: boolean;
    }>;
    elsewhere: boolean;
    id: string;
    label: string;
    level: string;
    lowered: boolean;
    narrowed: string | null;
    nature: string;
    now: string;
    tone: Tone;
    widest: string;
  }>;
  broken: boolean;
  budget: {
    cap: string;
    cap_value: string;
    default: string;
    left: boolean;
    spent: string;
  };
  count_days: number;
  counts: Array<{
    done: number;
    id: string;
    undone: number;
    what: string;
  }>;
  fixed: Array<string>;
  ledger: Array<{
    at: string;
    cause: string;
    id: number;
    level: string;
    summary: string;
    tool: string;
    undoable: boolean;
    undone: boolean;
    undone_note: string;
    what: string;
    zone: string | null;
  }>;
  levels: Array<Array<string>>;
  narrow: {
    about: string;
    days: number;
    days_max: number;
    days_min: number;
    label: string;
    on: boolean;
    undos: number;
    undos_max: number;
    undos_min: number;
  };
  outside: Array<Array<string>>;
  parts?: {
    dreams: {
      broken: boolean;
      bundle_note: string;
      cleanup: boolean;
      compact: boolean;
      compact_note: string;
      consolidate: boolean;
      enabled: boolean;
      evaluate: boolean;
      first_backup: string | null;
      keep_revisions: number;
      kept: Array<{
        days: number;
        default: number;
        id: string;
        label: string;
        name: string;
        note: string;
      }>;
      last_dream: {
        at: string;
        ok: boolean;
        text: string;
      } | null;
      lesson_add_action: string;
      lesson_limits: {
        active: number;
        text: number;
        word: number;
        words: number;
      };
      lesson_runs: Array<{
        label: string;
        name: string;
        value: string;
      }>;
      lessons: Array<{
        created: string;
        edit_action: string;
        evidence_count: number;
        evidence_latest: string;
        id: number;
        locked_note: string;
        negative_count: number;
        origin: string;
        origin_label: string;
        pin_action: string;
        pin_label: string;
        pinned: boolean;
        pinned_label: string;
        retire_action: string;
        runs: Array<string>;
        scope_label: string;
        shown_count: number;
        shown_label: string;
        status: string;
        status_label: string;
        supported: string;
        text: string;
        tone: Tone;
        words_value: string;
      }>;
      lessons_count: string;
      lessons_note: string;
      lessons_retired: Array<{
        id: number;
        origin_label: string;
        restore_action: string;
        retire_reason: string;
        retired_on: string;
        scope_label: string;
        status_label: string;
        text: string;
      }>;
      limits: {
        days: Array<number>;
        keep_revisions: Array<number>;
        max_ops: Array<number>;
        model: number;
        night_usd: Array<number>;
      };
      max_ops: number;
      model: string;
      model_label: string;
      night_usd: number;
      nights: Array<{
        can_undo: boolean;
        corrections: Array<string>;
        cost: string;
        cost_usd: number;
        lesson_changes: Array<{
          action: string;
          action_label: string;
          id: number;
          status_label: string;
          text: string;
          tone: Tone;
        }>;
        lessons_line: string;
        night: string;
        note: string;
        ok: boolean;
        ops: Array<{
          at: string;
          decided: string | null;
          id: number;
          items: Array<{
            href: string;
            name: string;
          }>;
          kind: string;
          kind_label: string;
          line: string;
          night: string;
          reason: string;
          status: string;
          status_label: string;
          tone: Tone;
          undo_action: string;
          undoable: boolean;
        }>;
        ops_summary: string;
        pending: boolean;
        pending_label: string;
        removed: Array<{
          count: number;
          label: string;
        }>;
        removed_total: number;
        review_count: number;
        stages: Array<{
          key: string;
          label: string;
          ok: boolean;
          state: string;
          state_label: string;
          text: string;
          tone: Tone;
        }>;
        started: string;
        tone: Tone;
        took: string;
        undo_action: string;
      }>;
      reflect: boolean;
      review: Array<{
        href: string;
        id: string;
        kind: string;
        text: string;
      }>;
      review_night: string | null;
      schedule: string;
      suggestion_rules: Array<Array<string>>;
      suggestions: Array<{
        apply_action: string | null;
        apply_label: string;
        created: string;
        detail: string;
        expires: string;
        from_label: string;
        id: number;
        kind: string;
        kind_label: string;
        night: string;
        note: string;
        skip_action: string;
        skip_label: string;
        title: string;
        tone: Tone;
      }>;
      suggestions_count: string;
      suggestions_decided: Array<{
        by_label: string;
        decided: string | null;
        id: number;
        kind_label: string;
        night: string;
        outcome_note: string;
        status: string;
        status_label: string;
        title: string;
        tone: Tone;
      }>;
      suggestions_note: string;
      tomorrow: boolean;
      tomorrow_note: string;
      undo_note: string;
      view: string;
      waiting: Array<{
        apply_action: string | null;
        at: string;
        decided: unknown;
        dismiss_action: string;
        dismiss_label: string;
        id: number;
        items: Array<{
          href: string;
          name: string;
        }>;
        kind: string;
        kind_label: string;
        line: string;
        night: string;
        question: string | null;
        reason: string;
        status: string;
        status_label: string;
        tone: Tone;
      }>;
      waiting_href: string;
      waiting_note: string;
      waiting_total: number;
    };
    thinking: {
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
        theta_wake: number;
        w_effect: number;
        w_gap: number;
        w_relevance: number;
        w_urgency: number;
      };
      prepared: {
        date: string;
        text: string;
      };
      replay: unknown;
      signals: {
        discord_presence: boolean;
        gateway: boolean;
        pc_label: string;
        presence: {
          at: string;
          game: string;
          status: string;
          status_label: string;
        };
        presence_note: string;
        presence_refused: boolean;
        presence_refused_text: unknown;
        zone_label: string;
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
        kind_label: string;
        label: string | null;
        label_text: string | null;
        labels: Array<{
          label: string;
          value: string;
        }>;
        level_label: string | null;
        mode: string;
        reason_texts: Array<string>;
        reasons: Array<string>;
        score: number | null;
        speech: unknown;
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
    };
  };
  paused: boolean;
  ponder: {
    backoff_label: string;
    labels: Array<{
      label: string;
      value: string;
    }>;
    next: {
      at: string;
      why: string;
    } | null;
    note: string;
    on: boolean;
    settings: {
      afternoon: string;
      batch_minutes: number;
      choices: {
        mode: Array<Array<string>>;
        session: Array<Array<string>>;
        talk: Array<Array<string>>;
      };
      daily_turns: number;
      gap_minutes: number;
      mode: string;
      mode_label: string;
      model: string;
      model_label: string;
      ranges: {
        batch_minutes: Array<number>;
        daily_turns: Array<number>;
        gap_minutes: Array<number>;
        turn_usd: Array<number>;
      };
      session: string;
      session_label: string;
      talk: string;
      talk_label: string;
      turn_usd: number;
    };
    streak: number;
    today: {
      cost: string;
      say_limit: number;
      says: number;
      turn_limit: number;
      turns: number;
    };
    turns: Array<{
      at: string;
      can_label: boolean;
      cost: string;
      id: number;
      label: string | null;
      label_text: string;
      next: string;
      outcome: string;
      outcome_label: string;
      said: Array<{
        delivery_label: string;
        text: string;
      }>;
      secs: number | null;
      summary: string;
      woke: Array<{
        kind_label: string;
        text: string;
      }>;
    }>;
    waiting: Array<{
      at: string;
      kind_label: string;
      text: string;
      urgent: boolean;
    }>;
  };
  preset: string;
  presets: Array<{
    id: string;
    label: string;
    selected: boolean;
  }>;
  self_tasks: {
    limits: {
      daily: string;
      minutes: string;
      open: string;
      usd: string;
    };
    open: Array<{
      can_stop: boolean;
      cause: string;
      id: string;
      source_label: string;
      started: string;
      status_label: string;
      status_tone: string;
      title: string;
    }>;
    recent: Array<{
      cause: string;
      cost: string;
      finished: string;
      id: string;
      minutes: string;
      result: string;
      status_label: string;
      status_tone: string;
      tainted: boolean;
      title: string;
    }>;
    today: number;
  };
  strict: boolean;
  tools: Array<Array<string>>;
  view: string;
  zones: {
    about: string;
    can_create: boolean;
    count: number;
    create: {
      review_default: number;
      review_max: number;
      review_min: number;
    };
    inactive: string | null;
    items: Array<{
      close_question: string;
      done: number;
      id: string;
      interests: Array<string>;
      log: Array<{
        at: string;
        text: string;
      }>;
      narrowed: Array<string>;
      next_review: string;
      override_form: Array<{
        choices: Array<{
          id: string;
          label: string;
          selected: boolean;
        }>;
        global: string | null;
        item: string;
        label: string;
      }>;
      overrides: Array<{
        global: string | null;
        item: string;
        label: string;
        level: string;
      }>;
      purpose: string;
      review_every: string;
      review_question: string;
      status_label: string;
      title: string;
      undone: number;
      week: string;
    }>;
    limit: number;
    open_goals: number;
  };
}

/** `extra`: browser_handover */
export interface ExtraBrowserHandover {
  auto: boolean;
  available: boolean;
  drag: {
    hint: string;
    x: number;
    y: number;
  } | null;
  extend: {
    can: boolean;
    label: string;
    left: number;
    max: number;
    note: string;
  };
  fill: {
    account: string;
    account_name: string;
    buttons: Array<{
      kind: string;
      label: string;
    }>;
    note: string;
  } | null;
  hold_ms: {
    default: number;
    max: number;
    min: number;
  } | null;
  left_secs: number | null;
  mode: string;
  mode_hint: string;
  modes: Array<{
    key: string;
    label: string;
    selected: boolean;
  }>;
  record: {
    account: string | null;
    account_name: string | null;
    choices: Array<{
      id: string;
      name: string;
    }>;
    help: string;
    label: string;
    notes: Array<string>;
    on: boolean;
    steps: number;
  };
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

/** `extra`: dreams_dreams */
export interface ExtraDreamsDreams {
  broken: boolean;
  bundle_note: string;
  cleanup: boolean;
  compact: boolean;
  compact_note: string;
  consolidate: boolean;
  enabled: boolean;
  evaluate: boolean;
  first_backup: string | null;
  keep_revisions: number;
  kept: Array<{
    days: number;
    default: number;
    id: string;
    label: string;
    name: string;
    note: string;
  }>;
  last_dream: {
    at: string;
    ok: boolean;
    text: string;
  } | null;
  lesson_add_action: string;
  lesson_limits: {
    active: number;
    text: number;
    word: number;
    words: number;
  };
  lesson_runs: Array<{
    label: string;
    name: string;
    value: string;
  }>;
  lessons: Array<{
    created: string;
    edit_action: string;
    evidence_count: number;
    evidence_latest: string;
    id: number;
    locked_note: string;
    negative_count: number;
    origin: string;
    origin_label: string;
    pin_action: string;
    pin_label: string;
    pinned: boolean;
    pinned_label: string;
    retire_action: string;
    runs: Array<string>;
    scope_label: string;
    shown_count: number;
    shown_label: string;
    status: string;
    status_label: string;
    supported: string;
    text: string;
    tone: Tone;
    words_value: string;
  }>;
  lessons_count: string;
  lessons_note: string;
  lessons_retired: Array<{
    id: number;
    origin_label: string;
    restore_action: string;
    retire_reason: string;
    retired_on: string;
    scope_label: string;
    status_label: string;
    text: string;
  }>;
  limits: {
    days: Array<number>;
    keep_revisions: Array<number>;
    max_ops: Array<number>;
    model: number;
    night_usd: Array<number>;
  };
  max_ops: number;
  model: string;
  model_label: string;
  night_usd: number;
  nights: Array<{
    can_undo: boolean;
    corrections: Array<string>;
    cost: string;
    cost_usd: number;
    lesson_changes: Array<{
      action: string;
      action_label: string;
      id: number;
      status_label: string;
      text: string;
      tone: Tone;
    }>;
    lessons_line: string;
    night: string;
    note: string;
    ok: boolean;
    ops: Array<{
      at: string;
      decided: string | null;
      id: number;
      items: Array<{
        href: string;
        name: string;
      }>;
      kind: string;
      kind_label: string;
      line: string;
      night: string;
      reason: string;
      status: string;
      status_label: string;
      tone: Tone;
      undo_action: string;
      undoable: boolean;
    }>;
    ops_summary: string;
    pending: boolean;
    pending_label: string;
    removed: Array<{
      count: number;
      label: string;
    }>;
    removed_total: number;
    review_count: number;
    stages: Array<{
      key: string;
      label: string;
      ok: boolean;
      state: string;
      state_label: string;
      text: string;
      tone: Tone;
    }>;
    started: string;
    tone: Tone;
    took: string;
    undo_action: string;
  }>;
  reflect: boolean;
  review: Array<{
    href: string;
    id: string;
    kind: string;
    text: string;
  }>;
  review_night: string | null;
  schedule: string;
  suggestion_rules: Array<Array<string>>;
  suggestions: Array<{
    apply_action: string | null;
    apply_label: string;
    created: string;
    detail: string;
    expires: string;
    from_label: string;
    id: number;
    kind: string;
    kind_label: string;
    night: string;
    note: string;
    skip_action: string;
    skip_label: string;
    title: string;
    tone: Tone;
  }>;
  suggestions_count: string;
  suggestions_decided: Array<{
    by_label: string;
    decided: string | null;
    id: number;
    kind_label: string;
    night: string;
    outcome_note: string;
    status: string;
    status_label: string;
    title: string;
    tone: Tone;
  }>;
  suggestions_note: string;
  tomorrow: boolean;
  tomorrow_note: string;
  undo_note: string;
  view: string;
  waiting: Array<{
    apply_action: string | null;
    at: string;
    decided: unknown;
    dismiss_action: string;
    dismiss_label: string;
    id: number;
    items: Array<{
      href: string;
      name: string;
    }>;
    kind: string;
    kind_label: string;
    line: string;
    night: string;
    question: string | null;
    reason: string;
    status: string;
    status_label: string;
    tone: Tone;
  }>;
  waiting_href: string;
  waiting_note: string;
  waiting_total: number;
}

/** `extra`: logins_logins */
export interface ExtraLoginsLogins {
  accounts: Array<{
    builtin: boolean;
    can_confirm: boolean;
    can_forget: boolean;
    factors: {
      mail_sender: string;
      mail_text: string;
      order: string;
      order_label: string;
      tone: Tone;
      totp: boolean;
      totp_text: string;
    };
    id: string;
    keep: {
      check: {
        done: boolean;
        label: string;
        note: string;
        tone: Tone;
        when: string;
      };
      choices: Array<{
        label: string;
        value: string;
      }>;
      days: string;
      restore_text: string;
      stash_text: string;
      stashed: boolean;
    };
    label: string;
    last_login: string;
    login_host: string;
    login_via: {
      via: string | null;
      via_choices: Array<{
        label: string;
        value: string;
      }>;
      via_locked_text: string;
      via_text: string;
      via_warning: string;
      waiting: boolean;
      waiting_text: string;
    };
    marked: boolean;
    marked_text: string;
    name: string;
    origin: string;
    realm: Array<string>;
    realm_rule: string;
    recipe: {
      approved_when: string;
      badge: string;
      can_retry: boolean;
      delete_question: string;
      fail_note: string;
      fail_text: string;
      has: boolean;
      last_fail: string;
      last_ok: string;
      lines: Array<string>;
      source_label: string;
      summary: string;
      tone: Tone;
    };
    saved: boolean;
    saved_text: string;
    state: string;
    state_label: string;
    state_note: string;
    state_when: string;
    tone: Tone;
  }>;
  enabled: boolean;
  factor_notes: Array<string>;
  factor_orders: Array<{
    label: string;
    value: string;
  }>;
  keeping: {
    default_days: number;
    night: boolean;
    night_help: string;
    stash: boolean;
  };
  limits: {
    label: number;
    mail_sender: number;
    realm: number;
  };
  via_warning: string;
  view: string;
}

/** `extra`: memory_entry */
export interface ExtraMemoryEntry {
  entry: {
    archived_at: string | null;
    body: string;
    created_at: string;
    revision: number;
    section: string;
    slug: string;
    summary: string;
    title: string;
    ui: {
      archived: boolean;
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

/** `extra`: rooms_detail */
export interface ExtraRoomsDetail {
  actions: {
    can_stop: boolean;
    stop_block: string | null;
    stop_question: string;
    stop_url: string;
  };
  agent_rooms_href: string;
  back: string | null;
  earlier_href: string | null;
  latest_href: string | null;
  messages: Array<{
    at: string;
    body: string;
    external: boolean;
    external_note: string | null;
    files: Array<{
      href: string;
      id: string;
      name: string;
    }>;
    fold: boolean;
    id: number;
    kind: string;
    kind_label: string;
    kind_tone: string;
    one_line: string;
    recipient_name: string | null;
    sender: {
      avatar_url: string | null;
      href: string | null;
      icon: string;
      id: string;
      kind: string;
      name: string;
      rank_label: string | null;
    };
  }>;
  refresh_secs: number | null;
  room: {
    agent: {
      avatar_url: string | null;
      href: string;
      icon: string;
      id: string;
      kind: string;
      name: string;
      rank_label: string;
    };
    budget_usd: number;
    closed_at: string | null;
    cost_usd: number;
    created_at: string;
    href: string;
    id: string;
    kind: string;
    kind_label: string;
    last: {
      at: string;
      kind_label: string;
      sender_name: string;
      text: string;
    };
    open: boolean;
    root: string;
    root_label: string;
    status: string;
    status_label: string;
    status_note: string | null;
    status_tone: string;
    tainted: boolean;
    task: {
      href: string;
      id: string;
      status_label: string;
      title: string;
    } | null;
    title: string;
    turns: number;
    turns_max: number;
    updated_at: string;
  };
  view: string;
}

/** `extra`: rooms_list */
export interface ExtraRoomsList {
  filter: {
    agent: string | null;
    agent_name: string | null;
    agents: Array<{
      current: boolean;
      href: string;
      key: string;
      label: string;
    }>;
    any: boolean;
    clear_href: string;
    state: string;
    states: Array<{
      current: boolean;
      href: string;
      key: string;
      label: string;
    }>;
  };
  limits: {
    daily_wakes_max: number;
    open_max: number;
    stale_days: number;
    turns_max: number;
  };
  pager: {
    next_href: string | null;
    page: number;
    pages: number;
    prev_href: string | null;
    range_label: string;
    total: number;
  };
  rooms: Array<{
    agent: {
      avatar_url: string | null;
      href: string;
      icon: string;
      id: string;
      kind: string;
      name: string;
      rank_label: string;
    };
    budget_usd: number;
    closed_at: string | null;
    cost_usd: number;
    created_at: string;
    href: string;
    id: string;
    kind: string;
    kind_label: string;
    last: {
      at: string;
      kind_label: string;
      sender_name: string;
      text: string;
    };
    open: boolean;
    root: string;
    root_label: string;
    status: string;
    status_label: string;
    status_note: string | null;
    status_tone: string;
    tainted: boolean;
    task: {
      href: string;
      id: string;
      status_label: string;
      title: string;
    } | null;
    title: string;
    turns: number;
    turns_max: number;
    updated_at: string;
  }>;
  view: string;
}

/** `extra`: rooms_missing */
export interface ExtraRoomsMissing {
  back: string | null;
  id: string;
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
    failures: number;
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
    failures: number;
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
    theta_wake: number;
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
      theta_wake: number;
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
    kind_label: string;
    label: string | null;
    label_text: string | null;
    labels: Array<{
      label: string;
      value: string;
    }>;
    level_label: string | null;
    mode: string;
    reason_texts: Array<string>;
    reasons: Array<string>;
    score: number | null;
    speech: unknown;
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
