//! The window: a passphrase screen while the store is locked, and the list of
//! secrets once it is open.

use crate::api;
use kssui_model::{Shown, Status};
use leptos::prelude::*;
use leptos::task::spawn_local;
use std::time::Duration;

#[component]
pub fn App() -> impl IntoView {
    let status = RwSignal::new(Status::locked());

    // The agent locks on its own clock (and when the screen locks), so ask it
    // rather than keep a countdown of our own.
    let refresh = move || {
        spawn_local(async move {
            if let Ok(now) = api::status().await {
                status.set(now);
            }
        })
    };
    refresh();
    set_interval(refresh, Duration::from_secs(1));

    view! {
        <main class="h-screen flex flex-col bg-white text-slate-900 dark:bg-slate-900 dark:text-slate-100">
            {move || {
                if status.get().unlocked() {
                    view! { <Open status /> }.into_any()
                } else {
                    view! { <Locked status /> }.into_any()
                }
            }}
        </main>
    }
}

/// The passphrase screen.
#[component]
fn Locked(status: RwSignal<Status>) -> impl IntoView {
    let passphrase = RwSignal::new(String::new());
    let error = RwSignal::new(None::<String>);
    let busy = RwSignal::new(false);

    let submit = move |ev: leptos::ev::SubmitEvent| {
        ev.prevent_default();
        if busy.get() {
            return;
        }
        busy.set(true);
        error.set(None);
        let typed = passphrase.get();
        spawn_local(async move {
            match api::unlock(&typed).await {
                Ok(now) => status.set(now),
                Err(e) => error.set(Some(e)),
            }
            // Do not keep what was typed once it has been sent.
            passphrase.set(String::new());
            busy.set(false);
        });
    };

    view! {
        <form class="m-auto w-80 flex flex-col gap-3" on:submit=submit>
            <h1 class="text-xl font-semibold">"KeepSecretsSafe"</h1>
            <p class="text-sm text-slate-500 dark:text-slate-400">"The store is locked."</p>
            <input
                type="password"
                autocomplete="off"
                placeholder="Passphrase"
                class="rounded border border-slate-300 bg-white px-3 py-2 dark:border-slate-600 dark:bg-slate-800"
                prop:value=move || passphrase.get()
                on:input:target=move |ev| passphrase.set(ev.target().value())
            />
            <button
                type="submit"
                class="rounded bg-indigo-600 px-3 py-2 font-medium text-white hover:bg-indigo-500 disabled:opacity-50"
                disabled=move || busy.get() || passphrase.get().is_empty()
            >
                {move || if busy.get() { "Unlocking…" } else { "Unlock" }}
            </button>
            {move || error.get().map(|e| view! { <p class="text-sm text-red-600 dark:text-red-400">{e}</p> })}
        </form>
    }
}

/// The open store: its secrets, and the one chosen.
#[component]
fn Open(status: RwSignal<Status>) -> impl IntoView {
    let names = RwSignal::new(Vec::<String>::new());
    let filter = RwSignal::new(String::new());
    let chosen = RwSignal::new(None::<String>);
    let problem = RwSignal::new(None::<String>);

    spawn_local(async move {
        match api::list().await {
            Ok(all) => names.set(all),
            Err(e) => problem.set(Some(e)),
        }
    });

    let lock_now = move |_| {
        // Drop the secret from the page before asking to lock.
        chosen.set(None);
        spawn_local(async move {
            if let Ok(now) = api::lock().await {
                status.set(now);
            }
        });
    };

    let shown = move || {
        let needle = filter.get().to_lowercase();
        names
            .get()
            .into_iter()
            .filter(|n| n.to_lowercase().contains(&needle))
            .collect::<Vec<_>>()
    };

    view! {
        <header class="flex items-center gap-3 border-b border-slate-200 px-4 py-2 dark:border-slate-700">
            <h1 class="font-semibold">"KeepSecretsSafe"</h1>
            <span class="text-sm text-slate-500 dark:text-slate-400">
                {move || format!("locks in {}", status.get().countdown())}
            </span>
            <button
                class="ml-auto rounded border border-slate-300 px-3 py-1 text-sm hover:bg-slate-100 dark:border-slate-600 dark:hover:bg-slate-800"
                on:click=lock_now
            >
                "Lock now"
            </button>
        </header>
        <div class="flex min-h-0 flex-1">
            <nav class="flex w-72 min-h-0 flex-col gap-2 border-r border-slate-200 p-3 dark:border-slate-700">
                <input
                    type="search"
                    placeholder="Search"
                    class="rounded border border-slate-300 bg-white px-3 py-1.5 dark:border-slate-600 dark:bg-slate-800"
                    prop:value=move || filter.get()
                    on:input:target=move |ev| filter.set(ev.target().value())
                />
                {move || problem.get().map(|e| view! { <p class="text-sm text-red-600 dark:text-red-400">{e}</p> })}
                <ul class="min-h-0 flex-1 overflow-y-auto">
                    <For each=shown key=|n| n.clone() let:name>
                        {
                            let pick = name.clone();
                            let label = name.clone();
                            let current = name.clone();
                            view! {
                                <li>
                                    <button
                                        class="w-full truncate rounded px-2 py-1 text-left hover:bg-slate-100 dark:hover:bg-slate-800"
                                        class=("bg-slate-100", move || chosen.get().as_deref() == Some(current.as_str()))
                                        on:click=move |_| chosen.set(Some(pick.clone()))
                                    >
                                        {label}
                                    </button>
                                </li>
                            }
                        }
                    </For>
                </ul>
            </nav>
            <section class="min-w-0 flex-1 overflow-y-auto p-4">
                {move || match chosen.get() {
                    Some(name) => view! { <Secret name status /> }.into_any(),
                    None => {
                        view! {
                            <p class="text-slate-500 dark:text-slate-400">"Choose a secret."</p>
                        }
                            .into_any()
                    }
                }}
            </section>
        </div>
    }
}

/// One secret, hidden until asked for.
#[component]
fn Secret(name: String, status: RwSignal<Status>) -> impl IntoView {
    let contents = RwSignal::new(None::<Result<Shown, String>>);
    let revealed = RwSignal::new(false);

    // Fetch it only when revealed, so a secret you only looked at stays on
    // the other side of the boundary.
    let title = name.clone();
    let reveal = move |_| {
        if revealed.get() {
            revealed.set(false);
            contents.set(None);
            return;
        }
        let name = name.clone();
        spawn_local(async move {
            contents.set(Some(api::show(&name).await));
            revealed.set(true);
        });
    };

    // When the store locks, forget what was shown.
    Effect::new(move |_| {
        if !status.get().unlocked() {
            revealed.set(false);
            contents.set(None);
        }
    });

    view! {
        <h2 class="mb-3 break-all text-lg font-semibold">{title}</h2>
        <button
            class="mb-3 rounded border border-slate-300 px-3 py-1 text-sm hover:bg-slate-100 dark:border-slate-600 dark:hover:bg-slate-800"
            on:click=reveal
        >
            {move || if revealed.get() { "Hide" } else { "Reveal" }}
        </button>
        {move || {
            contents
                .get()
                .map(|result| match result {
                    Ok(Shown::Text(text)) => {
                        view! {
                            <pre class="whitespace-pre-wrap break-all rounded bg-slate-100 p-3 font-mono text-sm dark:bg-slate-800">
                                {text}
                            </pre>
                        }
                            .into_any()
                    }
                    Ok(Shown::Binary { len }) => {
                        view! {
                            <p class="text-slate-500 dark:text-slate-400">
                                {format!("Not text ({len} bytes), so it is not shown.")}
                            </p>
                        }
                            .into_any()
                    }
                    Err(e) => {
                        view! { <p class="text-sm text-red-600 dark:text-red-400">{e}</p> }
                            .into_any()
                    }
                })
        }}
    }
}
