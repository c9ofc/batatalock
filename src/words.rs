use crate::{pack::Item, steam};
use std::{
    fs,
    sync::atomic::{AtomicU8, Ordering},
};

static LANG: AtomicU8 = AtomicU8::new(1);

pub struct Words {
    pub title: String,
    pub text: String,
}

pub fn current() -> u8 {
    LANG.load(Ordering::Relaxed)
}

pub fn say(pt: &'static str, en: &'static str, es: &'static str) -> &'static str {
    match current() {
        0 => pt,
        2 => es,
        _ => en,
    }
}

pub fn choose(lang: u8) {
    LANG.store(lang, Ordering::Relaxed);
    let home = steam::home();
    let _ = fs::create_dir_all(&home);
    let _ = fs::write(home.join("lang.txt"), ["pt", "en", "es"][lang as usize]);
}

#[cfg(windows)]
fn system() -> String {
    winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
        .open_subkey(r"Control Panel\International")
        .and_then(|k| k.get_value("LocaleName"))
        .unwrap_or_default()
}

#[cfg(not(windows))]
fn system() -> String {
    std::env::var("LANG").unwrap_or_default()
}

pub fn start() {
    let name = std::env::var("BATATALOCK_LANG")
        .or_else(|_| fs::read_to_string(steam::home().join("lang.txt")))
        .unwrap_or_else(|_| system());
    let lang = match name.trim().get(..2) {
        Some("pt") => 0,
        Some("es") => 2,
        _ => 1,
    };
    LANG.store(lang, Ordering::Relaxed);
}

pub fn number(s: &str) -> String {
    if current() == 1 {
        s.into()
    } else {
        s.replace('.', ",")
    }
}

pub fn order(i: &Item) -> usize {
    [
        "extreme",
        "video",
        "lowdetailmap",
        "particles",
        "brighterlighting",
        "cloth",
        "ragdolls",
        "soundcap",
        "gameinfo",
        "hpbars",
        "ticklines",
        "hud",
    ]
    .iter()
    .position(|id| *id == i.id)
    .unwrap_or(99)
}

type Said = [&'static str; 3];

fn known(id: &str) -> Option<(Said, Said)> {
    const NONE: Said = ["", "", ""];
    Some(match id {
        "extreme" => (
            ["Modo batata", "Potato mode", "Modo patata"],
            [
                "Corta textura, sombra de lâmpada e prédios do fundo.",
                "Cuts textures, lamp shadows and background buildings.",
                "Recorta texturas, sombras de lámparas y edificios del fondo.",
            ],
        ),
        "video" => (
            ["Vídeo no baixo", "Low video", "Video en bajo"],
            [
                "Põe as opções de vídeo do jogo no baixo.",
                "Sets the game's video options to low.",
                "Pone las opciones de video del juego en bajo.",
            ],
        ),
        "lowdetailmap" => (
            ["Mapa leve", "Light map", "Mapa ligero"],
            [
                "Troca texturas e materiais do mapa por versões simples.",
                "Swaps map textures and materials for simple ones.",
                "Cambia texturas y materiales del mapa por versiones simples.",
            ],
        ),
        "particles" => (
            ["Menos partículas", "Fewer particles", "Menos partículas"],
            [
                "Tira brilho, fumaça e faísca das habilidades.",
                "Removes glow, smoke and sparks from abilities.",
                "Quita brillo, humo y chispas de las habilidades.",
            ],
        ),
        "brighterlighting" => (
            ["Mapa claro", "Bright map", "Mapa claro"],
            [
                "Clareia o mapa e apaga o brilho das lâmpadas.",
                "Brightens the map and turns off lamp glow.",
                "Aclara el mapa y apaga el brillo de las lámparas.",
            ],
        ),
        "cloth" => (
            ["Sem capas", "No capes", "Sin capas"],
            [
                "Tira casacos, capas e saias de 17 heróis.",
                "Removes coats, capes and skirts from 17 heroes.",
                "Quita abrigos, capas y faldas de 17 héroes.",
            ],
        ),
        "ragdolls" => (
            ["Sem corpos", "No bodies", "Sin cuerpos"],
            [
                "Quem morre some em vez de cair no chão.",
                "The dead vanish instead of dropping to the floor.",
                "Quien muere desaparece en vez de caer al suelo.",
            ],
        ),
        "soundcap" => (
            ["Som leve", "Light sound", "Sonido ligero"],
            [
                "Limita o som a 60 atualizações por segundo.",
                "Limits sound to 60 updates per second.",
                "Limita el sonido a 60 actualizaciones por segundo.",
            ],
        ),
        "gameinfo" => (
            ["Ajustes do motor", "Engine settings", "Ajustes del motor"],
            [
                "Comandos gravados no gameinfo.gi.",
                "Commands saved in gameinfo.gi.",
                "Comandos guardados en gameinfo.gi.",
            ],
        ),
        "hpbars" => (
            ["Barra de vida", "Health bar", "Barra de vida"],
            [
                "Aliado azul, inimigo amarelo, com o número em cima.",
                "Allies blue, enemies yellow, number on top.",
                "Aliado azul, enemigo amarillo, con el número arriba.",
            ],
        ),
        "ticklines" => (
            ["Barra sem riscos", "Bar without ticks", "Barra sin marcas"],
            [
                "Tira as divisões da barra de vida.",
                "Removes the divisions on the health bar.",
                "Quita las divisiones de la barra de vida.",
            ],
        ),
        "hud" => (
            ["HUD++", "HUD++", "HUD++"],
            [
                "Recarga em segundos, almas do time e tempo dos chefes.",
                "Cooldowns in seconds, team souls and boss timers.",
                "Recargas en segundos, almas del equipo y tiempo de jefes.",
            ],
        ),
        "vanilla" => (["Do jogo", "Game default", "Del juego"], NONE),
        "cumulative" => (["Somado", "Added up", "Sumado"], NONE),
        "hidden" => (["Escondido", "Hidden", "Oculto"], NONE),
        "stock" => (["Rastro normal", "Normal tracers", "Rastro normal"], NONE),
        "reduced" => (["Rastro fraco", "Faint tracers", "Rastro tenue"], NONE),
        "33" => (["33% (360p)", "33% (360p)", "33% (360p)"], NONE),
        "22" => (["22% (240p)", "22% (240p)", "22% (240p)"], NONE),
        "360" => (
            ["Tela toda 360p", "360p full screen", "Pantalla 360p"],
            NONE,
        ),
        "144" => (
            ["Tela toda 144p", "144p full screen", "Pantalla 144p"],
            NONE,
        ),
        "240" => (
            ["Tela toda 240p", "240p full screen", "Pantalla 240p"],
            NONE,
        ),
        "keep" => (["A que já uso", "Leave as is", "La que ya uso"], NONE),
        "sharp" => (["Até 512 px", "Up to 512 px", "Hasta 512 px"], NONE),
        "blurred" => (["Borrada", "Blurred", "Borrosa"], NONE),
        "flat" => (["Sem textura", "No textures", "Sin texturas"], NONE),
        _ => return None,
    })
}

pub fn item(i: &Item) -> Words {
    let lang = current() as usize;
    match known(&i.id) {
        Some((title, text)) => Words {
            title: title[lang].into(),
            text: text[lang].into(),
        },
        None => Words {
            title: i.title.clone(),
            text: i.text.clone(),
        },
    }
}

pub fn warning(i: &Item) -> String {
    match i.id.as_str() {
        "cloth" => say(
            "Dá conflito com mod de skin.",
            "Conflicts with skin mods.",
            "Choca con mods de skins.",
        ),
        "ragdolls" => say(
            "Falha na ult do Doorman.",
            "Glitches in Doorman's ult.",
            "Falla en la ulti de Doorman.",
        ),
        "extreme" => say(
            "Herói fica sem sombra.",
            "Heroes lose shadows.",
            "Héroes sin sombra.",
        ),
        "ticklines" | "hpbars" | "hud" => "",
        _ => return i.warn.clone(),
    }
    .into()
}

pub fn missing() -> &'static str {
    say(
        "Não achei a pasta do Deadlock",
        "Deadlock's folder wasn't found",
        "No encontré la carpeta de Deadlock",
    )
}

pub fn no_pack() -> &'static str {
    say(
        "Não consegui carregar os mods",
        "Couldn't load the mods",
        "No pude cargar los mods",
    )
}

pub fn remove() -> (&'static str, &'static str) {
    (
        say(
            "Tirar os mods do jogo?",
            "Remove the mods from the game?",
            "¿Quitar los mods del juego?",
        ),
        say(
            "Só sai o que o Batatalock instalou.",
            "Only what Batatalock installed is removed.",
            "Solo se quita lo que instaló Batatalock.",
        ),
    )
}
