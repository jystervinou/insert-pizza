//! Interface languages: English is the base, with French, Spanish and
//! Japanese translations. Strings are looked up by their English text, so a
//! missing translation simply shows English.

use std::{collections::HashMap, sync::OnceLock};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Lang {
    #[default]
    En,
    Fr,
    Es,
    Ja,
}

impl Lang {
    pub fn code(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Fr => "fr",
            Self::Es => "es",
            Self::Ja => "ja",
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        match code.get(..2)?.to_ascii_lowercase().as_str() {
            "en" => Some(Self::En),
            "fr" => Some(Self::Fr),
            "es" => Some(Self::Es),
            "ja" => Some(Self::Ja),
            _ => None,
        }
    }

    /// Name of the language in itself, for the options screen.
    pub fn name(self) -> &'static str {
        match self {
            Self::En => "ENGLISH",
            Self::Fr => "FRANÇAIS",
            Self::Es => "ESPAÑOL",
            Self::Ja => "日本語",
        }
    }
}

/// (English, French, Spanish, Japanese). "{}" marks where a value goes.
const TABLE: &[(&str, &str, &str, &str)] = &[
    // Lists
    ("ALL", "TOUS", "TODOS", "ぜんぶ"),
    ("FAVES", "FAVORIS", "FAVORITOS", "おきにいり"),
    ("RECENT", "RÉCENTS", "RECIENTES", "さいきん"),
    ("2 PLAYERS", "2 JOUEURS", "2 JUGADORES", "2にんプレイ"),
    ("VERTICAL", "VERTICAL", "VERTICAL", "たてがめん"),
    // Header and status
    ("FREE PLAY", "PIÈCES ILLIMITÉES", "JUEGO LIBRE", "フリープレイ"),
    ("CREDIT 0", "CRÉDIT 0", "CRÉDITO 0", "クレジット 0"),
    ("RECORD {}", "RECORD {}", "RÉCORD {}", "ハイスコア {}"),
    ("MODDED", "MODIFIÉ", "MODIFICADO", "かいぞう"),
    ("THIS GAME'S MODS", "MODS DE CE JEU", "MODS DE ESTE JUEGO", "このゲームのMOD"),
    ("YOUR AI'S CHANGES TO THIS GAME: ON, OFF OR DELETE", "LES CHANGEMENTS DE TON IA DANS CE JEU : OUI, NON OU SUPPRIMER", "LOS CAMBIOS DE TU IA EN ESTE JUEGO: SÍ, NO O BORRAR", "AIがかえたところ：オン、オフ、さくじょ"),
    ("GAME MODS", "MODS DU JEU", "MODS DEL JUEGO", "ゲームMOD"),
    ("CHANGES YOUR AI MADE IN THIS GAME.", "LES CHANGEMENTS FAITS PAR TON IA DANS CE JEU.", "LOS CAMBIOS QUE TU IA HIZO EN ESTE JUEGO.", "AIがこのゲームでかえたところ。"),
    ("THE GAME FILES ARE NEVER TOUCHED: OFF = THE ORIGINAL GAME.", "LES FICHIERS DU JEU NE SONT JAMAIS TOUCHÉS : NON = LE JEU D'ORIGINE.", "LOS ARCHIVOS NUNCA SE TOCAN: NO = EL JUEGO ORIGINAL.", "ファイルはそのまま：オフ＝オリジナル"),
    ("LEFT/RIGHT: ON OR OFF - TAB: SHARE - FAVORITE TWICE: DELETE", "GAUCHE/DROITE : OUI OU NON - TAB : PARTAGER - FAVORI 2 FOIS : SUPPRIMER", "IZQUIERDA/DERECHA: SÍ O NO - TAB: COMPARTIR - FAVORITO 2 VECES: BORRAR", "ひだり/みぎ：オン・オフ　TAB：シェア　おきにいり2かい：さくじょ"),
    ("SHARE", "PARTAGER", "COMPARTIR", "シェア"),
    ("READY TO SEND, ON YOUR DESKTOP: {}", "PRÊT À ENVOYER, SUR TON BUREAU : {}", "LISTO PARA ENVIAR, EN TU ESCRITORIO: {}", "デスクトップにできたよ：{}"),
    ("COULD NOT SAVE THE MOD FILE", "IMPOSSIBLE D'ENREGISTRER LE FICHIER DU MOD", "NO SE PUDO GUARDAR EL ARCHIVO DEL MOD", "MODファイルをほぞんできない"),
    ("NEW MOD FOR {}: PLAY IT!", "NOUVEAU MOD POUR {} : À TOI DE JOUER !", "NUEVO MOD PARA {}: ¡A JUGAR!", "{} にあたらしいMOD！あそぼう！"),
    ("MOD KEPT FOR {}: ADD THE GAME TO PLAY IT", "MOD GARDÉ POUR {} : AJOUTE LE JEU POUR Y JOUER", "MOD GUARDADO PARA {}: AÑADE EL JUEGO PARA JUGARLO", "{} のMODをほぞん：ゲームをいれてね"),
    ("THIS FILE IS NOT A MOD FOR INSERT PIZZA", "CE FICHIER N'EST PAS UN MOD POUR INSERT PIZZA", "ESTE ARCHIVO NO ES UN MOD PARA INSERT PIZZA", "これはINSERT PIZZAのMODじゃないよ"),
    ("A NEW MOD! LET'S TRY IT!", "UN NOUVEAU MOD ! ON L'ESSAIE ?", "¡UN MOD NUEVO! ¡A PROBARLO!", "あたらしいMOD！ためそう！"),
    ("PRESS FAVORITE AGAIN TO DELETE {}", "APPUIE ENCORE SUR FAVORI POUR SUPPRIMER {}", "PULSA FAVORITO OTRA VEZ PARA BORRAR {}", "もういちど おきにいりで {} をさくじょ"),
    ("ASK YOUR AI FOR MORE: TEXTS, COLOURS, YOUR PHOTO, VOICES...", "DEMANDE-EN D'AUTRES À TON IA : TEXTES, COULEURS, TA PHOTO, DES VOIX...", "PIDE MÁS A TU IA: TEXTOS, COLORES, TU FOTO, VOCES...", "AIにもっとたのもう：もじ、いろ、しゃしん、こえ…"),
    ("MODS OFF", "MODS COUPÉS", "MODS APAGADOS", "MODオフ"),
    ("PHOTO SAVED AS \"{}\". ASK YOUR AI TO PUT IT IN A GAME!", "PHOTO RANGÉE SOUS « {} ». DEMANDE À TON IA DE LA METTRE DANS UN JEU !", "FOTO GUARDADA COMO «{}». ¡PIDE A TU IA QUE LA PONGA EN UN JUEGO!", "しゃしん「{}」をほぞん。AIにゲームに入れてもらおう！"),
    ("COULD NOT READ THIS PHOTO: TRY A JPEG OR PNG", "PHOTO ILLISIBLE : ESSAIE UN JPEG OU UN PNG", "FOTO ILEGIBLE: PRUEBA UN JPEG O PNG", "しゃしんがよめない：JPEGかPNGで"),
    ("MOD ON", "MOD ACTIVÉ", "MOD ACTIVADO", "MODオン"),
    ("MOD OFF: THE ORIGINAL GAME", "MOD COUPÉ : LE JEU D'ORIGINE", "MOD APAGADO: EL JUEGO ORIGINAL", "MODオフ：オリジナル"),
    ("MOD DELETED. TO UNDO: LOAD A SETUP", "MOD SUPPRIMÉ. POUR ANNULER : CHARGER UNE CONFIG", "MOD BORRADO. PARA DESHACER: CARGAR UNA CONFIG", "MODをさくじょ。もどす：せっていをよみこむ"),
    ("POWER CUT? ALL FIXED!", "COUPURE DE COURANT ? TOUT EST RÉPARÉ !", "¿CORTE DE LUZ? ¡TODO ARREGLADO!", "ていでん？ぜんぶなおしたよ！"),
    ("SETTINGS REPAIRED AFTER A POWER CUT", "RÉGLAGES RÉPARÉS APRÈS UNE COUPURE", "AJUSTES REPARADOS TRAS UN CORTE", "ていでんのあと せっていをなおしたよ"),
    ("SOME GAME FILES WERE DAMAGED: REPAIRED", "FICHIERS DU JEU ABÎMÉS : RÉPARÉS", "ARCHIVOS DEL JUEGO DAÑADOS: REPARADOS", "ゲームのファイルをなおしたよ"),
    ("ARCADE PANEL", "PANNEAU ARCADE", "PANEL ARCADE", "アーケードパネル"),
    ("LAPTOP KEYS", "CLAVIER PORTABLE", "TECLADO PORTÁTIL", "ノートPCキー"),
    ("{} PADS", "{} MANETTES", "{} MANDOS", "パッド {}"),
    ("1 PAD", "1 MANETTE", "1 MANDO", "パッド 1"),
    ("CHECKING YOUR ROMS", "VÉRIFICATION DES ROMS", "REVISANDO TUS ROMS", "ROMをチェックちゅう"),
    ("{} READY", "{} PRÊTS", "{} LISTOS", "{} こ OK"),
    ("WINDOW", "FENÊTRE", "VENTANA", "ウィンドウ"),
    // Search
    ("SEARCH", "CHERCHER", "BUSCAR", "さがす"),
    ("FIND", "CHERCHE", "BUSCA", "さがす"),
    ("{} FOUND", "{} TROUVÉS", "{} ENCONTRADOS", "{} けん"),
    ("PRESS {} - OR TYPE LIKE A HIGH SCORE!", "APPUIE SUR {} - OU TAPE COMME UN HIGH SCORE !", "PULSA {} - ¡O ESCRIBE COMO UN RÉCORD!", "{} をおしてね - ハイスコアみたいに入力！"),
    ("BUTTON 4", "BOUTON 4", "BOTÓN 4", "ボタン4"),
    // Empty lists
    ("CHECKING...", "VÉRIFICATION...", "REVISANDO...", "チェックちゅう..."),
    ("YOUR GAMES ARE ON THEIR WAY", "TES JEUX ARRIVENT", "TUS JUEGOS ESTÁN LLEGANDO", "ゲームがもうすぐくるよ"),
    ("NO MATCH", "AUCUN JEU", "SIN RESULTADOS", "みつからない"),
    ("TRY FEWER LETTERS", "ESSAIE AVEC MOINS DE LETTRES", "PRUEBA CON MENOS LETRAS", "もじをへらしてみてね"),
    ("NO FAVES YET", "PAS ENCORE DE FAVORIS", "SIN FAVORITOS AÚN", "おきにいりはまだないよ"),
    ("PRESS FAVE ON A GAME YOU LOVE", "AJOUTE UN JEU QUE TU AIMES", "MARCA UN JUEGO QUE TE GUSTE", "すきなゲームをおきにいりに！"),
    ("NOTHING YET", "RIEN POUR L'INSTANT", "NADA TODAVÍA", "まだなにもないよ"),
    ("PLAY A GAME, IT WILL SHOW HERE", "JOUE, ÇA APPARAÎTRA ICI", "JUEGA Y APARECERÁ AQUÍ", "あそぶとここにでるよ"),
    ("NO GAMES", "AUCUN JEU", "NO HAY JUEGOS", "ゲームがないよ"),
    ("GET FREE GAMES OR ADD ROMS", "PRENDS DES JEUX GRATUITS OU AJOUTE DES ROMS", "CONSIGUE JUEGOS GRATIS O AÑADE ROMS", "むりょうゲームをゲット！"),
    // Monitor
    ("TUNING...", "RÉGLAGE...", "SINTONIZANDO...", "チューニングちゅう..."),
    ("TAKING A PICTURE...", "PHOTO EN COURS...", "HACIENDO UNA FOTO...", "しゃしんをとってるよ..."),
    ("NO SIGNAL", "PAS DE SIGNAL", "SIN SEÑAL", "シグナルなし"),
    ("LOADING GAMES", "CHARGEMENT DES JEUX", "CARGANDO JUEGOS", "ゲームをよみこみちゅう"),
    ("NOTHING HERE", "RIEN ICI", "NADA AQUÍ", "なにもないよ"),
    ("INSERT GAMES!", "INSÈRE DES JEUX !", "¡METE JUEGOS!", "ゲームをいれてね！"),
    ("GET 10 FREE GAMES", "10 JEUX GRATUITS", "10 JUEGOS GRATIS", "むりょうゲーム10こ"),
    ("ADD MY ROM FILES", "AJOUTER MES ROMS", "AÑADIR MIS ROMS", "ROMをついか"),
    ("OR DROP .ZIP FILES ON THIS WINDOW", "OU DÉPOSE DES .ZIP SUR CETTE FENÊTRE", "O SUELTA ARCHIVOS .ZIP AQUÍ", ".ZIPをここにドロップしてもOK"),
    ("WELCOME TO INSERT PIZZA", "BIENVENUE CHEZ INSERT PIZZA", "BIENVENIDO A INSERT PIZZA", "INSERT PIZZAへようこそ"),
    // Plate
    ("VERSION", "VERSION", "VERSIÓN", "バージョン"),
    ("{} BTN", "{} BOUT.", "{} BOT.", "ボタン{}"),
    ("START", "START", "START", "スタート"),
    ("PLAY!", "JOUER !", "¡JUGAR!", "あそぶ！"),
    ("BUTTON 1", "BOUTON 1", "BOTÓN 1", "ボタン1"),
    ("ENTER", "ENTRÉE", "INTRO", "ENTER"),
    // Footer actions
    ("PLAY", "JOUER", "JUGAR", "あそぶ"),
    ("FAVE", "FAVORI", "FAVORITO", "すき"),
    ("LUCKY", "HASARD", "SUERTE", "ルーレット"),
    ("OPTIONS", "OPTIONS", "OPCIONES", "せってい"),
    // Mascot
    ("HI! I'M PEPPI. LET'S PLAY!", "SALUT ! MOI C'EST PEPPI. ON JOUE ?", "¡HOLA! SOY PEPPI. ¡A JUGAR!", "ペッピだよ！あそぼう！"),
    ("BOTTOM LEFT BUTTON = SEARCH BY LETTERS", "BOUTON EN BAS À GAUCHE = CHERCHER PAR LETTRES", "BOTÓN DE ABAJO A LA IZQUIERDA = BUSCAR POR LETRAS", "ひだりしたのボタンでもじさがし"),
    ("{} = SEARCH BY LETTERS", "{} = CHERCHER PAR LETTRES", "{} = BUSCAR POR LETRAS", "{} でもじさがし"),
    ("THIS BUTTON - OR TYPE LIKE A HIGH SCORE!", "CE BOUTON - OU TAPE COMME UN HIGH SCORE !", "ESTE BOTÓN - ¡O ESCRIBE COMO UN RÉCORD!", "このボタン - ハイスコアみたいに入力！"),
    ("PRESS S TO SEARCH A GAME", "APPUIE SUR S POUR CHERCHER", "PULSA S PARA BUSCAR", "Sでゲームをさがせるよ"),
    ("COIN = ROULETTE! FEELING LUCKY?", "COIN = ROULETTE ! TU TENTES ?", "COIN = ¡RULETA! ¿SUERTE?", "コインでルーレット！"),
    ("SELECT = ROULETTE! FEELING LUCKY?", "SELECT = ROULETTE ! TU TENTES ?", "SELECT = ¡RULETA! ¿SUERTE?", "SELECTでルーレット！"),
    ("PRESS R FOR THE ROULETTE!", "R POUR LA ROULETTE !", "¡PULSA R PARA LA RULETA!", "Rでルーレット！"),
    ("LEFT / RIGHT JUMPS A-B-C...", "GAUCHE / DROITE : SAUT A-B-C...", "IZQ. / DER. SALTA A-B-C...", "ひだり/みぎで A-B-C ジャンプ"),
    ("TOP MIDDLE BUTTON = ADD TO FAVES", "BOUTON DU MILIEU EN HAUT = AJOUTER AUX FAVORIS", "BOTÓN CENTRAL DE ARRIBA = AÑADIR A FAVORITOS", "うえのまんなかのボタンでおきにいり"),
    ("{} = ADD TO FAVES", "{} = AJOUTER AUX FAVORIS", "{} = AÑADIR A FAVORITOS", "{} でおきにいり"),
    ("PRESS F TO ADD A FAVE", "F POUR AJOUTER UN FAVORI", "PULSA F PARA FAVORITO", "Fでおきにいり"),
    ("IN GAME: HOLD START + COIN TO EXIT", "EN JEU : START + COIN 2 SEC POUR QUITTER", "EN JUEGO: START + COIN PARA SALIR", "ゲーム中: START+COINながおしでおわり"),
    ("FREE PLAY! NO COINS NEEDED", "PIÈCES ILLIMITÉES ! APPUIE SUR START", "¡JUEGO LIBRE! SIN MONEDAS", "フリープレイ！コインいらないよ"),
    ("SUGOI!", "SUGOI !", "¡SUGOI!", "すごい！"),
    ("KAWAII!", "KAWAII !", "¡KAWAII!", "かわいい！"),
    ("DAISUKI!", "DAISUKI !", "¡DAISUKI!", "だいすき！"),
    ("NICE PICK!", "BON CHOIX !", "¡BUENA ELECCIÓN!", "いいね！"),
    ("BYE BYE, FAVE...", "BYE BYE, FAVORI...", "ADIÓS, FAVORITO...", "ばいばい..."),
    ("TYPE OR PICK LETTERS!", "TAPE OU CHOISIS DES LETTRES !", "¡ESCRIBE O ELIGE LETRAS!", "もじをえらんでね！"),
    ("ROULETTE! DOKI DOKI...", "ROULETTE ! DOKI DOKI...", "¡RULETA! DOKI DOKI...", "ルーレット！ドキドキ..."),
    ("THIS ONE! IKUZO!", "CELUI-LÀ ! IKUZO !", "¡ESTE! ¡IKUZO!", "これだ！いくぞ！"),
    ("LEAVING ALREADY? PRESS AGAIN", "DÉJÀ ? APPUIE ENCORE POUR QUITTER", "¿YA TE VAS? PULSA OTRA VEZ", "もうおわり？もういちどおして"),
    ("YATTA! NEW GAMES!", "YATTA ! DES NOUVEAUX JEUX !", "¡YATTA! ¡JUEGOS NUEVOS!", "やった！あたらしいゲーム！"),
    ("SUGOI! FREE GAMES!", "SUGOI ! DES JEUX GRATUITS !", "¡SUGOI! ¡JUEGOS GRATIS!", "すごい！むりょうゲーム！"),
    ("WAKU WAKU! NEW GAMES!", "WAKU WAKU ! DES JEUX !", "¡WAKU WAKU! ¡JUEGOS!", "わくわく！"),
    ("ARCADE STICK! KAKKOII!", "STICK ARCADE ! KAKKOII !", "¡STICK ARCADE! ¡KAKKOII!", "アーケードスティック！かっこいい！"),
    ("NEW FRIEND! YOROSHIKU!", "NOUVEL AMI ! YOROSHIKU !", "¡NUEVO AMIGO! ¡YOROSHIKU!", "あたらしいともだち！よろしく！"),
    ("IKUZO! GOOD LUCK!", "IKUZO ! BONNE CHANCE !", "¡IKUZO! ¡SUERTE!", "いくぞ！がんばって！"),
    ("OKAERI! WELCOME BACK!", "OKAERI ! BON RETOUR !", "¡OKAERI! ¡BIENVENIDO!", "おかえり！"),
    ("GOMEN... ASK THE ASSISTANT?", "GOMEN... DEMANDE À L'ASSISTANT ?", "GOMEN... ¿PREGUNTA AL ASISTENTE?", "ごめん...アシスタントにきいてみて"),
    // Toasts
    ("+{} FREE GAMES! CHECKING THEM...", "+{} JEUX GRATUITS ! VÉRIFICATION...", "¡+{} JUEGOS GRATIS! REVISANDO...", "むりょうゲーム+{}！チェックちゅう..."),
    ("YOU ALREADY HAVE ALL THE FREE GAMES", "TU AS DÉJÀ TOUS LES JEUX GRATUITS", "YA TIENES TODOS LOS JUEGOS GRATIS", "むりょうゲームはぜんぶあるよ"),
    ("DOWNLOAD FAILED. IS THE INTERNET ON?", "ÉCHEC DU TÉLÉCHARGEMENT. INTERNET ?", "FALLÓ LA DESCARGA. ¿HAY INTERNET?", "ダウンロードしっぱい。ネットは？"),
    ("ARCADE STICK READY: {}", "STICK ARCADE PRÊT : {}", "STICK ARCADE LISTO: {}", "アーケードスティックOK: {}"),
    ("NEW CONTROLLER: {}", "NOUVELLE MANETTE : {}", "NUEVO MANDO: {}", "あたらしいコントローラー: {}"),
    ("CONTROLLER UNPLUGGED", "MANETTE DÉBRANCHÉE", "MANDO DESCONECTADO", "コントローラーがはずれたよ"),
    ("CHECKING ALL YOUR GAMES AGAIN...", "NOUVELLE VÉRIFICATION DE TOUS TES JEUX...", "REVISANDO TODOS TUS JUEGOS...", "ぜんぶのゲームをチェックしなおし..."),
    ("PLUG IN THE CHARGER FOR FULL SPEED", "BRANCHE LE CHARGEUR POUR LA PLEINE VITESSE", "CONECTA EL CARGADOR PARA IR A TODA VELOCIDAD", "じゅうでんきをつないで フルスピードに"),
    ("{} WAS SLOW: LIGHTER SCREEN EFFECT", "{} RAMAIT : EFFET D'ÉCRAN ALLÉGÉ", "{} IBA LENTO: EFECTO MÁS LIGERO", "{} がおそかった：がめんのこうかをかるく"),
    ("OOPS! {} DID NOT START", "OUPS ! {} N'A PAS DÉMARRÉ", "¡UPS! {} NO ARRANCÓ", "あれ？{} がはじまらない"),
    ("{} IS RUNNING", "{} EST EN COURS", "{} ESTÁ EN MARCHA", "{} をプレイちゅう"),
    ("SCREEN PLUGGED IN - CLICK FULLSCREEN TO PLAY ON IT", "ÉCRAN BRANCHÉ - CLIQUE SUR PLEIN ÉCRAN POUR JOUER DESSUS", "PANTALLA CONECTADA - PULSA COMPLETA PARA JUGAR EN ELLA", "がめんをつないだ - ぜんがめんをクリック"),
    ("WINDOW MODE - FULLSCREEN BUTTON OR CMD+CTRL+F", "MODE FENÊTRE - BOUTON PLEIN ÉCRAN OU CMD+CTRL+F", "MODO VENTANA - BOTÓN COMPLETA O CMD+CTRL+F", "ウィンドウ - ぜんがめんボタン / CMD+CTRL+F"),
    ("WINDOW MODE - FULLSCREEN BUTTON OR F11", "MODE FENÊTRE - BOUTON PLEIN ÉCRAN OU F11", "MODO VENTANA - BOTÓN COMPLETA O F11", "ウィンドウ - ぜんがめんボタン / F11"),
    ("WINDOW MODE - CMD+CTRL+F FOR FULLSCREEN", "MODE FENÊTRE - CMD+CTRL+F POUR LE PLEIN ÉCRAN", "MODO VENTANA - CMD+CTRL+F PANTALLA COMPLETA", "ウィンドウ - CMD+CTRL+F でぜんがめん"),
    ("WINDOW MODE - F11 FOR FULLSCREEN", "MODE FENÊTRE - F11 POUR LE PLEIN ÉCRAN", "MODO VENTANA - F11 PANTALLA COMPLETA", "ウィンドウ - F11 でぜんがめん"),
    ("FULLSCREEN - MOVE THE MOUSE FOR THE WINDOW BUTTON", "PLEIN ÉCRAN - BOUGE LA SOURIS POUR LE BOUTON FENÊTRE", "PANTALLA COMPLETA - MUEVE EL RATÓN PARA EL BOTÓN", "ぜんがめん - マウスをうごかすとボタン"),
    ("ADDING GAMES...", "AJOUT DES JEUX...", "AÑADIENDO JUEGOS...", "ゲームをついかちゅう..."),
    ("DOWNLOADING FREE GAMES...", "TÉLÉCHARGEMENT DES JEUX GRATUITS...", "DESCARGANDO JUEGOS GRATIS...", "むりょうゲームをダウンロードちゅう..."),
    // Options
    ("CONTROLS", "COMMANDES", "CONTROLES", "そうさ"),
    ("AUTO: {}", "AUTO : {}", "AUTO: {}", "じどう: {}"),
    ("SCREEN LOOK", "RENDU ÉCRAN", "ASPECTO", "がめんのみため"),
    ("CRT TUBE", "TUBE CRT", "TUBO CRT", "ブラウンかん"),
    ("CRT DELUXE", "CRT DELUXE", "CRT DELUXE", "ブラウンかんDX"),
    ("SMOOTHED", "LISSÉ", "SUAVIZADO", "なめらか"),
    ("NO EFFECT", "AUCUN EFFET", "SIN EFECTO", "エフェクトなし"),
    ("TV MARGINS", "MARGES TV", "MÁRGENES TV", "テレビのよはく"),
    ("HOW TO PLAY", "COMMENT JOUER", "CÓMO JUGAR", "あそびかた"),
    ("SAVE HI-SCORES", "SAUVER LES SCORES", "GUARDAR RÉCORDS", "ハイスコアをほぞん"),
    ("GAME VOLUME", "VOLUME DES JEUX", "VOLUMEN JUEGOS", "ゲームのおんりょう"),
    ("SOUND OUT", "SORTIE SON", "SALIDA DE SONIDO", "おとのでぐち"),
    ("MENU SOUNDS", "BRUITAGES", "SONIDOS MENÚ", "こうかおん"),
    ("MUSIC", "MUSIQUE", "MÚSICA", "おんがく"),
    ("AUTO PICTURES", "PHOTOS AUTO", "FOTOS AUTO", "じどうしゃしん"),
    ("DISPLAY", "AFFICHAGE", "PANTALLA", "ひょうじ"),
    ("FULLSCREEN", "PLEIN ÉCRAN", "COMPLETA", "ぜんがめん"),
    ("LANGUAGE", "LANGUE", "IDIOMA", "げんご"),
    ("GET FREE GAMES", "JEUX GRATUITS", "JUEGOS GRATIS", "むりょうゲーム"),
    ("ADD GAME FILES", "AJOUTER DES JEUX", "AÑADIR JUEGOS", "ゲームをついか"),
    ("SAVE MY SETUP", "SAUVER MA CONFIG", "GUARDAR MI CONFIG", "せっていをほぞん"),
    ("LOAD A SETUP", "CHARGER UNE CONFIG", "CARGAR UNA CONFIG", "せっていをよみこみ"),
    ("QUIT INSERT PIZZA", "QUITTER INSERT PIZZA", "SALIR DE INSERT PIZZA", "INSERT PIZZAをおわる"),
    ("ON", "OUI", "SÍ", "ON"),
    ("OFF", "NON", "NO", "OFF"),
    ("AUTO", "AUTO", "AUTO", "じどう"),
    ("AUTO PICKS ARCADE PANEL WHEN AN ARCADE STICK IS PLUGGED IN", "AUTO CHOISIT ARCADE QUAND UN STICK EST BRANCHÉ", "AUTO ELIGE ARCADE SI HAY UN STICK CONECTADO", "スティックをつなぐとじどうでアーケードに"),
    ("START PLAYS RIGHT AWAY, NO COIN NEEDED", "START MET LA PIÈCE ET LANCE LA PARTIE", "START EMPIEZA YA, SIN MONEDAS", "STARTですぐあそべる"),
    ("INSERT A COIN BEFORE START, LIKE AT THE ARCADE", "METS UNE PIÈCE AVANT START, COMME EN SALLE", "METE UNA MONEDA ANTES DE START, COMO EN LA SALA", "STARTのまえにコインをいれてね"),
    ("NO EFFECT = RAW CRISP PIXELS. CRT = CURVED TUBE WITH SCANLINES", "AUCUN EFFET = PIXELS BRUTS. CRT = TUBE COURBÉ AVEC LIGNES", "SIN EFECTO = PÍXELES PUROS. CRT = TUBO CURVO", "エフェクトなし=くっきりドット。CRT=ブラウンかん"),
    ("SHRINK THE PICTURE IF YOUR TV CUTS THE EDGES", "RÉDUIS L'IMAGE SI TA TV COUPE LES BORDS", "REDUCE LA IMAGEN SI TU TV CORTA LOS BORDES", "テレビがはしをきるならちいさく"),
    ("SHOW THE CONTROLS WHEN A GAME STARTS", "MONTRE LES COMMANDES AU DÉBUT DU JEU", "MUESTRA LOS CONTROLES AL EMPEZAR", "ゲームのはじめにそうさをひょうじ"),
    ("KEEP HIGH SCORE TABLES BETWEEN PLAYS", "GARDE LES MEILLEURS SCORES", "GUARDA LAS TABLAS DE RÉCORDS", "ハイスコアをのこす"),
    ("SOUND VOLUME IN GAMES", "VOLUME DU SON EN JEU", "VOLUMEN DEL SONIDO EN JUEGO", "ゲームのおと"),
    ("AUTO = THE TV'S SPEAKERS WHEN THE ARCADE IS FULLSCREEN ON IT", "AUTO = LE SON DE LA TÉLÉ QUAND L'ARCADE EST EN PLEIN ÉCRAN DESSUS", "AUTO = EL SONIDO DE LA TELE EN PANTALLA COMPLETA", "じどう = ぜんがめんのテレビからおと"),
    ("BLEEPS AND BLOOPS IN THIS MENU", "LES BIP-BIP DE CE MENU", "LOS PITIDOS DE ESTE MENÚ", "メニューのピコピコおと"),
    ("CHIPTUNE MUSIC IN THIS MENU", "MUSIQUE CHIPTUNE DANS LE MENU", "MÚSICA CHIPTUNE EN EL MENÚ", "メニューのチップチューン"),
    ("MUSIC IN THIS MENU. ALL THE WAY DOWN: OFF", "MUSIQUE DU MENU. TOUT EN BAS : COUPÉE", "MÚSICA DEL MENÚ. AL MÍNIMO: APAGADA", "メニューのおんがく。いちばんしたでオフ"),
    ("TAKE A PICTURE OF EACH GAME IN THE BACKGROUND", "PHOTOGRAPHIE CHAQUE JEU EN ARRIÈRE-PLAN", "HACE UNA FOTO DE CADA JUEGO", "ゲームのしゃしんをじどうでとる"),
    ("SHORTCUT: CMD+CTRL+F OR F11", "RACCOURCI : CMD+CTRL+F OU F11", "ATAJO: CMD+CTRL+F O F11", "ショートカット: CMD+CTRL+F / F11"),
    ("SHORTCUT: F11", "RACCOURCI : F11", "ATAJO: F11", "ショートカット: F11"),
    ("AUTO = THE LANGUAGE OF THIS COMPUTER", "AUTO = LA LANGUE DE CET ORDINATEUR", "AUTO = EL IDIOMA DEL ORDENADOR", "じどう=このパソコンのげんご"),
    ("10 ARCADE GAMES OFFERED BY THEIR AUTHORS (MAMEDEV.ORG)", "10 JEUX OFFERTS PAR LEURS AUTEURS (MAMEDEV.ORG)", "10 JUEGOS REGALADOS POR SUS AUTORES", "さくしゃがくれた10このゲーム"),
    ("PICK ROM .ZIP FILES, OR DROP THEM ON THIS WINDOW", "CHOISIS DES .ZIP OU DÉPOSE-LES ICI", "ELIGE .ZIP O SUÉLTALOS AQUÍ", ".ZIPをえらぶかドロップ"),
    ("SETTINGS, FAVORITES, HI-SCORES, SAVES IN ONE FILE", "RÉGLAGES, FAVORIS, SCORES, SAUVEGARDES EN UN FICHIER", "AJUSTES, FAVORITOS, RÉCORDS EN UN ARCHIVO", "せってい・おきにいり・スコアを1ファイルに"),
    ("YOUR CURRENT SETUP IS SAVED FIRST, NOTHING IS LOST", "LA CONFIG ACTUELLE EST SAUVÉE AVANT, RIEN N'EST PERDU", "LA CONFIG ACTUAL SE GUARDA ANTES", "いまのせっていはさきにほぞんされるよ"),
    ("SEE YOU SOON!", "À BIENTÔT !", "¡HASTA PRONTO!", "またね！"),
    ("ALL 4 YELLOW CORNERS VISIBLE? THEN IT'S PERFECT", "LES 4 COINS JAUNES SONT VISIBLES ? PARFAIT", "¿VES LAS 4 ESQUINAS AMARILLAS? PERFECTO", "きいろい4つのかどがみえたらOK"),
    // Play
    ("GET READY!", "PRÊT ?", "¡PREPÁRATE!", "じゅんびはいい？"),
    ("IKUZO!", "IKUZO !", "¡IKUZO!", "いくぞ！"),
    ("TO EXIT A GAME: HOLD START + COIN, OR PRESS ESC", "POUR QUITTER : START + COIN 2 SEC, OU ÉCHAP", "PARA SALIR: START + COIN, O ESC", "おわるとき: START+COINながおし か ESC"),
    ("ROULETTE!", "ROULETTE !", "¡RULETA!", "ルーレット！"),
    ("DOKI DOKI!", "DOKI DOKI !", "¡DOKI DOKI!", "ドキドキ！"),
    ("PRESS ANY BUTTON", "APPUIE SUR UN BOUTON", "PULSA UN BOTÓN", "ボタンをおしてね"),
    // Attract
    ("PRESS START", "APPUIE SUR START", "PULSA START", "スタートをおしてね"),
    ("INSERT COIN", "INSÉREZ UNE PIÈCE", "INSERTA MONEDA", "コインをいれてね"),
    ("HALL OF FAME", "TABLEAU D'HONNEUR", "SALÓN DE LA FAMA", "でんどういり"),
    ("NO RECORDS YET!", "PAS ENCORE DE RECORDS !", "¡AÚN NO HAY RÉCORDS!", "まだきろくがないよ！"),
    ("PLAY A GAME TO ENTER THE HALL OF FAME", "JOUE POUR ENTRER AU TABLEAU D'HONNEUR", "JUEGA PARA ENTRAR EN LA FAMA", "あそんででんどういりしよう"),
    ("RANK", "RANG", "PUESTO", "じゅんい"),
    ("GAME", "JEU", "JUEGO", "ゲーム"),
    ("PLAYS", "PARTIES", "PARTIDAS", "かいすう"),
    ("ASOBOU! LET'S PLAY!", "ASOBOU ! ON JOUE ?", "¡ASOBOU! ¡A JUGAR!", "あそぼう！"),
    // In game (MAME)
    ("MOVE", "BOUGER", "MOVER", "いどう"),
    ("ARROW KEYS", "FLÈCHES", "FLECHAS", "やじるしキー"),
    ("START (FREE PLAY)", "START (PIÈCE AUTO)", "START (GRATIS)", "スタート（フリー）"),
    ("PAUSE", "PAUSE", "PAUSA", "ポーズ"),
    ("SCREENSHOT", "CAPTURE D'ÉCRAN", "CAPTURA", "スクリーンショット"),
    ("NEW GAME FILES: {}! CHECKING...", "NOUVEAUX JEUX : {} ! VÉRIFICATION...", "JUEGOS NUEVOS: {}! COMPROBANDO...", "あたらしいゲーム: {}! チェックちゅう..."),
    ("NEW GAME FILES: {}! CHECKING... ({} SKIPPED)", "NOUVEAUX JEUX : {} ! VÉRIFICATION... ({} IGNORÉS)", "JUEGOS NUEVOS: {}! COMPROBANDO... ({} OMITIDOS)", "あたらしいゲーム: {}! チェックちゅう... ({}こ スキップ)"),
    ("COULD NOT ADD {}", "IMPOSSIBLE D'AJOUTER {}", "NO SE PUDO AÑADIR {}", "{} をついかできません"),
    ("ALREADY IN YOUR LIBRARY", "DÉJÀ DANS TA COLLECTION", "YA ESTÁ EN TU COLECCIÓN", "もうはいってるよ"),
    ("COULD NOT ADD GAMES: {}", "IMPOSSIBLE D'AJOUTER LES JEUX : {}", "NO SE PUDIERON AÑADIR: {}", "ゲームをついかできません: {}"),
    ("SETUP SAVED: {}", "CONFIG SAUVÉE : {}", "CONFIGURACIÓN GUARDADA: {}", "せっていをほぞん: {}"),
    ("COULD NOT SAVE: {}", "IMPOSSIBLE DE SAUVER : {}", "NO SE PUDO GUARDAR: {}", "ほぞんできません: {}"),
    ("AI ASSISTANT", "ASSISTANT IA", "ASISTENTE IA", "AIアシスタント"),
    ("ON: YOUR AI CAN REACH THIS ARCADE", "OUI : TON IA PEUT JOINDRE TA BORNE", "SÍ: TU IA PUEDE ACCEDER A TU ARCADE", "オン: AIがつながります"),
    ("LET AN AI LOOK AFTER THIS ARCADE FROM A COMPUTER", "UNE IA S'OCCUPE DE TA BORNE DEPUIS UN ORDI", "UNA IA CUIDA TU ARCADE DESDE UN ORDENADOR", "パソコンからAIがおせわします"),
    ("YOUR AI CAN LOOK AFTER THIS ARCADE:", "TON IA PEUT S'OCCUPER DE TA BORNE :", "TU IA PUEDE CUIDAR DE TU ARCADE:", "AIがアーケードをおせわします:"),
    ("TURN IT ON TO GET THE ADDRESS FOR YOUR AI.", "ACTIVE-LE POUR AVOIR L'ADRESSE À DONNER À TON IA.", "ACTÍVALO PARA VER LA DIRECCIÓN PARA TU IA.", "オンにするとAIのためのアドレスがでます。"),
    ("ON YOUR COMPUTER, OPEN THIS ADDRESS IN A BROWSER:", "SUR TON ORDI, OUVRE CETTE ADRESSE DANS UN NAVIGATEUR :", "EN TU ORDENADOR, ABRE ESTA DIRECCIÓN EN UN NAVEGADOR:", "パソコンのブラウザでこのアドレスをひらいてね:"),
    ("ADDRESS OF THIS ARCADE:", "ADRESSE DE TA BORNE :", "DIRECCIÓN DE TU ARCADE:", "このアーケードのアドレス:"),
    ("IT SHOWS, STEP BY STEP, HOW TO CONNECT YOUR AI:", "ELLE EXPLIQUE PAS À PAS COMMENT BRANCHER TON IA :", "EXPLICA PASO A PASO CÓMO CONECTAR TU IA:", "AIのつなぎかたをじゅんばんにせつめいします:"),
    ("YOUR AI, ON THIS COMPUTER OR ANOTHER ONE AT HOME", "TON IA, SUR CET ORDI OU UN AUTRE À LA MAISON", "TU IA, EN ESTE ORDENADOR U OTRO EN CASA", "このパソコンか、いえのほかのパソコンのAI"),
    ("NETWORK ACCESS", "ACCÈS RÉSEAU", "ACCESO DE RED", "ネットワーク"),
    ("NEW SECRET CODE", "NOUVEAU CODE SECRET", "NUEVO CÓDIGO SECRETO", "あたらしいひみつコード"),
    ("BACK", "RETOUR", "VOLVER", "もどる"),
    ("GAMES, SETTINGS, CONTROLS, HI-SCORES, PROBLEMS...", "JEUX, RÉGLAGES, COMMANDES, SCORES, SOUCIS...", "JUEGOS, AJUSTES, CONTROLES, RÉCORDS, PROBLEMAS...", "ゲーム、せってい、そうさ、ハイスコア、トラブル..."),
    ("EVERY CHANGE CAN BE UNDONE.", "CHAQUE CHANGEMENT PEUT ÊTRE ANNULÉ.", "CADA CAMBIO SE PUEDE DESHACER.", "へんこうはぜんぶもとにもどせます。"),
    ("OFF: NOTHING ON THE NETWORK CAN REACH THIS ARCADE.", "COUPÉ : RIEN SUR LE RÉSEAU NE PEUT JOINDRE TA BORNE.", "APAGADO: NADA EN LA RED PUEDE LLEGAR A TU ARCADE.", "オフ: ネットワークからはつながりません。"),
    ("COULD NOT START:", "IMPOSSIBLE DE DÉMARRER :", "NO SE PUDO INICIAR:", "はじめられません:"),
    ("NOT IN DEMO MODE", "PAS EN MODE DÉMO", "NO EN MODO DEMO", "デモモードではつかえません"),
    ("THIS COMPUTER OR ANOTHER ONE AT HOME: SAME ADDRESS.", "CET ORDI OU UN AUTRE À LA MAISON : MÊME ADRESSE.", "ESTE ORDENADOR U OTRO EN CASA: MISMA DIRECCIÓN.", "このパソコンでも、いえのほかのパソコンでもおなじアドレス。"),
    ("THE CODE AT THE END IS THE KEY: KEEP IT SECRET.", "LE CODE À LA FIN EST LA CLÉ : GARDE-LE SECRET.", "EL CÓDIGO DEL FINAL ES LA LLAVE: GUÁRDALO.", "さいごのコードがカギ。ひみつにしてね。"),
    ("THE OLD ADDRESS STOPS WORKING", "L'ANCIENNE ADRESSE NE MARCHERA PLUS", "LA DIRECCIÓN ANTERIOR DEJA DE FUNCIONAR", "まえのアドレスはつかえなくなります"),
    ("NEW CODE! THE OLD ADDRESS NO LONGER WORKS", "NOUVEAU CODE ! L'ANCIENNE ADRESSE NE MARCHE PLUS", "¡CÓDIGO NUEVO! LA DIRECCIÓN ANTERIOR YA NO FUNCIONA", "あたらしいコード！まえのアドレスはもうつかえません"),
    ("CHOOSE WHERE TO SAVE YOUR SETUP", "CHOISIS OÙ SAUVER TA CONFIG", "ELIGE DÓNDE GUARDAR TU CONFIGURACIÓN", "ほぞんするばしょをえらんでね"),
    ("SETUP LOADED! (YOUR PREVIOUS ONE WAS SAVED IN BACKUPS)", "CONFIG CHARGÉE ! (L'ANCIENNE EST DANS LES SAUVEGARDES)", "¡CONFIGURACIÓN CARGADA! (LA ANTERIOR ESTÁ EN COPIAS)", "せっていをよみこんだ! (まえのはバックアップにあるよ)"),
    ("NOT LOADED: {}", "PAS CHARGÉE : {}", "NO SE CARGÓ: {}", "よみこめません: {}"),
    ("CHOOSE A SETUP FILE", "CHOISIS UN FICHIER DE CONFIG", "ELIGE UN ARCHIVO DE CONFIGURACIÓN", "せっていファイルをえらんでね"),
    ("HOLD START + COIN", "MAINTIENS START + COIN", "MANTÉN START + COIN", "START+COINながおし"),
    ("HOLD START + SELECT", "MAINTIENS START + SELECT", "MANTÉN START + SELECT", "START+SELECTながおし"),
    ("BACK TO GAMES (PAD)", "RETOUR AUX JEUX (MANETTE)", "VOLVER A LOS JUEGOS (MANDO)", "ゲームいちらんへ (パッド)"),
    ("HOLD START + COIN: BACK TO GAMES", "MAINTIENS START + COIN : RETOUR AUX JEUX", "MANTÉN START + COIN: VOLVER A LOS JUEGOS", "START+COINながおし: ゲームいちらんへ"),
    ("HOLD START + SELECT: BACK TO GAMES", "MAINTIENS START + SELECT : RETOUR AUX JEUX", "MANTÉN START + SELECT: VOLVER A LOS JUEGOS", "START+SELECTながおし: ゲームいちらんへ"),
    ("IN GAME: PRESS ESC TO COME BACK", "EN JEU : ÉCHAP POUR REVENIR ICI", "EN JUEGO: ESC PARA VOLVER", "ゲーム中: ESCでもどる"),
    ("GAMEPAD: HOLD START + SELECT TO EXIT", "MANETTE : START + SELECT 2 SEC POUR QUITTER", "MANDO: MANTÉN START + SELECT PARA SALIR", "パッド: START+SELECTながおしでおわり"),
    ("TO EXIT A GAME: HOLD START + COIN", "POUR QUITTER : MAINTIENS START + COIN", "PARA SALIR: MANTÉN START + COIN", "おわるとき: START+COINながおし"),
    ("TO EXIT A GAME: PRESS ESC", "POUR QUITTER UN JEU : ÉCHAP", "PARA SALIR DE UN JUEGO: ESC", "おわるとき: ESC"),
    ("TO EXIT A GAME: ESC, OR HOLD START + SELECT ON THE PAD", "POUR QUITTER : ÉCHAP, OU START + SELECT SUR LA MANETTE", "PARA SALIR: ESC, O START + SELECT EN EL MANDO", "おわるとき: ESC か パッドのSTART+SELECTながおし"),
    ("HOLD", "MAINTIENS", "MANTÉN", "ながおし"),
    ("BACK TO GAMES", "RETOUR AUX JEUX", "VOLVER A LOS JUEGOS", "ゲームいちらんへ"),
    ("KEEP HOLDING TO EXIT", "GARDE APPUYÉ POUR QUITTER", "MANTÉN PULSADO PARA SALIR", "ながおしでおわり"),
    ("ANY BUTTON HIDES THIS", "UN BOUTON POUR CACHER", "UN BOTÓN PARA OCULTAR", "ボタンでけす"),
    ("BUTTON 2", "BOUTON 2", "BOTÓN 2", "ボタン2"),
    ("BUTTON 3", "BOUTON 3", "BOTÓN 3", "ボタン3"),
    ("BUTTON 5", "BOUTON 5", "BOTÓN 5", "ボタン5"),
    ("BUTTON 6", "BOUTON 6", "BOTÓN 6", "ボタン6"),
    // Maintenance
    ("SAVING YOUR SETUP...", "SAUVEGARDE DE TA CONFIG...", "GUARDANDO TU CONFIG...", "せっていをほぞんちゅう..."),
    ("LOADING SETUP...", "CHARGEMENT DE LA CONFIG...", "CARGANDO CONFIG...", "せっていをよみこみちゅう..."),
    // My data
    ("MY DATA", "MES DONNÉES", "MIS DATOS", "データ"),
    ("WHERE YOUR GAMES AND SAVES ARE. SAVE OR LOAD YOUR SETUP", "OÙ SONT TES JEUX ET TES SAUVEGARDES. SAUVER OU CHARGER TA CONFIG", "DÓNDE ESTÁN TUS JUEGOS Y PARTIDAS. GUARDAR O CARGAR TU CONFIG", "ゲームとセーブのばしょ・せっていのほぞんとよみこみ"),
    ("EVERYTHING INSERT PIZZA KEEPS IS IN ONE FOLDER:", "TOUT CE QU'INSERT PIZZA GARDE EST DANS UN SEUL DOSSIER :", "TODO LO QUE GUARDA INSERT PIZZA ESTÁ EN UNA CARPETA:", "INSERT PIZZAのデータはぜんぶこのフォルダに："),
    ("YOUR GAMES  (ROMS)", "TES JEUX  (ROMS)", "TUS JUEGOS  (ROMS)", "ゲーム（ROM）"),
    ("YOUR SETUP", "TA CONFIG", "TU CONFIG", "せってい"),
    ("THE REST", "LE RESTE", "EL RESTO", "そのほか"),
    ("{} GAMES", "{} JEUX", "{} JUEGOS", "ゲーム {}こ"),
    ("{} TO FIX", "{} À RÉPARER", "{} PARA ARREGLAR", "なおす {}こ"),
    ("{} MB", "{} MO", "{} MB", "{} MB"),
    ("{} GB", "{} GO", "{} GB", "{} GB"),
    ("NOT IN YOUR SETUP FILE: KEEP A COPY OF THEM", "PAS DANS LE FICHIER DE CONFIG : FAIS-EN UNE COPIE", "NO ESTÁN EN EL ARCHIVO DE CONFIG: HAZ UNA COPIA", "せっていファイルにははいらない：コピーしてね"),
    ("SETTINGS, FAVORITES, MODS, HI-SCORES, SAVES", "RÉGLAGES, FAVORIS, MODS, SCORES, SAUVEGARDES", "AJUSTES, FAVORITOS, MODS, RÉCORDS, PARTIDAS", "せってい・おきにいり・MOD・スコア・セーブ"),
    ("SAVED BY ITSELF EVERY DAY", "SAUVÉE TOUTE SEULE CHAQUE JOUR", "SE GUARDA SOLA CADA DÍA", "まいにちじどうでほぞん"),
    ("SAVED BY ITSELF EVERY DAY - LAST: JUST NOW", "SAUVÉE TOUTE SEULE CHAQUE JOUR - DERNIÈRE : À L'INSTANT", "SE GUARDA SOLA CADA DÍA - ÚLTIMA: AHORA MISMO", "まいにちじどうでほぞん - さいご：いま"),
    ("SAVED BY ITSELF EVERY DAY - LAST: {} H AGO", "SAUVÉE TOUTE SEULE CHAQUE JOUR - DERNIÈRE : IL Y A {} H", "SE GUARDA SOLA CADA DÍA - ÚLTIMA: HACE {} H", "まいにちじどうでほぞん - さいご：{}じかんまえ"),
    ("SAVED BY ITSELF EVERY DAY - LAST: {} DAYS AGO", "SAUVÉE TOUTE SEULE CHAQUE JOUR - DERNIÈRE : IL Y A {} JOURS", "SE GUARDA SOLA CADA DÍA - ÚLTIMA: HACE {} DÍAS", "まいにちじどうでほぞん - さいご：{}にちまえ"),
    ("GAME PICTURES, LOGS, CACHES", "IMAGES DES JEUX, JOURNAUX, CACHES", "IMÁGENES DE JUEGOS, REGISTROS, CACHÉS", "ゲームのがぞう・ログ・キャッシュ"),
    ("COMES BACK BY ITSELF", "SE RECRÉE TOUT SEUL", "SE REHACE SOLO", "じどうでもどる"),
    ("OPEN THE FOLDER", "OUVRIR LE DOSSIER", "ABRIR LA CARPETA", "フォルダをひらく"),
    ("ITS READ ME SAYS WHAT EACH PART IS", "SON LISEZ-MOI EXPLIQUE CHAQUE PARTIE", "SU LEEME EXPLICA CADA PARTE", "READ MEにせつめいがあるよ"),
    // A game already in the library
    ("ALREADY IN YOUR GAMES!", "DÉJÀ DANS TES JEUX !", "¡YA ESTÁ EN TUS JUEGOS!", "もうはいってるよ！"),
    ("REPLACE IT WITH {}?", "LE REMPLACER PAR {} ?", "¿CAMBIARLO POR {}?", "{} にいれかえる？"),
    ("THE ONE YOU HAD IS KEPT IN THE BACKUPS (MY DATA).", "L'ANCIEN EST GARDÉ DANS LES SAUVEGARDES (MES DONNÉES).", "EL ANTERIOR SE GUARDA EN LAS COPIAS (MIS DATOS).", "まえのはバックアップにのこるよ（データ）"),
    ("REPLACE", "REMPLACER", "CAMBIAR", "いれかえる"),
    ("KEEP THE ONE I HAD", "GARDER L'ANCIEN", "MANTENER EL MÍO", "まえのをのこす"),
    ("DON'T ASK AGAIN UNTIL INSERT PIZZA CLOSES", "NE PLUS DEMANDER JUSQU'À LA FERMETURE D'INSERT PIZZA", "NO PREGUNTAR MÁS HASTA CERRAR INSERT PIZZA", "INSERT PIZZAをとじるまできかない"),
    ("LEFT/RIGHT: CHOOSE - DOWN: THE BOX - ENTER: OK", "GAUCHE/DROITE : CHOISIR - BAS : LA CASE - ENTRÉE : OK", "IZQUIERDA/DERECHA: ELEGIR - ABAJO: LA CASILLA - ENTER: OK", "ひだり/みぎ：えらぶ　した：チェック　ENTER：OK"),
    ("LEFT/RIGHT: CHOOSE - DOWN: THE BOX - {} MORE FILES WAITING", "GAUCHE/DROITE : CHOISIR - BAS : LA CASE - {} AUTRES FICHIERS EN ATTENTE", "IZQUIERDA/DERECHA: ELEGIR - ABAJO: LA CASILLA - {} ARCHIVOS MÁS ESPERANDO", "ひだり/みぎ：えらぶ　した：チェック　あと{}こ"),
    ("{}: YOU KEEP THE ONE YOU HAD", "{} : TU GARDES L'ANCIEN", "{}: TE QUEDAS CON EL ANTERIOR", "{}：まえのをのこしたよ"),
    ("GAMES REPLACED: {}! THE OLD FILES ARE IN THE BACKUPS", "JEUX REMPLACÉS : {} ! LES ANCIENS SONT DANS LES SAUVEGARDES", "JUEGOS CAMBIADOS: {}! LOS ANTERIORES ESTÁN EN LAS COPIAS", "いれかえた：{}！まえのはバックアップに"),
    // Games this MAME cannot play
    ("TO FIX", "À RÉPARER", "ARREGLAR", "なおす"),
    ("YOUR AI CAN SAY WHICH FILES", "TON IA PEUT DIRE LESQUELS", "TU IA PUEDE DECIR CUÁLES", "AIがおしえてくれるよ"),
    ("DROP IT ON THE WINDOW, LIKE A GAME", "DÉPOSE-LE SUR LA FENÊTRE, COMME UN JEU", "SUÉLTALO EN LA VENTANA, COMO UN JUEGO", "ゲームみたいにウィンドウへドロップしてね"),
    ("IS IT THE RIGHT FILE? YOUR AI CAN HELP", "C'EST LE BON FICHIER ? TON IA PEUT AIDER", "¿ES EL ARCHIVO CORRECTO? TU IA PUEDE AYUDAR", "ただしいファイル？AIがてつだえるよ"),
    ("ALSO NEEDS {}", "IL FAUT AUSSI {}", "TAMBIÉN NECESITA {}", "{} もひつよう"),
    ("FILES MADE FOR ANOTHER MAME (THIS ONE IS {})", "FICHIERS FAITS POUR UN AUTRE MAME (CELUI-CI : {})", "ARCHIVOS HECHOS PARA OTRO MAME (ESTE ES {})", "べつのMAMEようのファイル（これは {}）"),
    ("1 FILE MISSING FOR MAME {}", "IL MANQUE 1 FICHIER POUR MAME {}", "FALTA 1 ARCHIVO PARA MAME {}", "ファイルが1こたりない（MAME {}）"),
    ("{} FILES MISSING FOR MAME {}", "IL MANQUE {} FICHIERS POUR MAME {}", "FALTAN {} ARCHIVOS PARA MAME {}", "ファイルが{}こたりない（MAME {}）"),
    ("NO FILE OF THIS GAME IN THE ARCHIVE", "AUCUN FICHIER DE CE JEU DANS L'ARCHIVE", "NINGÚN ARCHIVO DE ESTE JUEGO EN EL ARCHIVO", "このゲームのファイルがはいってない"),
    ("MAME {} HAS NO GAME BY THAT NAME", "MAME {} NE CONNAÎT AUCUN JEU À CE NOM", "MAME {} NO TIENE NINGÚN JUEGO CON ESE NOMBRE", "MAME {} にこのなまえのゲームはない"),
    ("MAME UPDATED TO {}: ALL YOUR GAMES STILL WORK!", "MAME MIS À JOUR ({}) : TOUS TES JEUX MARCHENT ENCORE !", "MAME ACTUALIZADO ({}): ¡TODOS TUS JUEGOS SIGUEN FUNCIONANDO!", "MAME {} にアップデート：ぜんぶあそべるよ！"),
    ("MAME UPDATED TO {}: {} GAMES TO FIX (GREY IN THE LIST)", "MAME MIS À JOUR ({}) : {} JEUX À RÉPARER (GRISÉS DANS LA LISTE)", "MAME ACTUALIZADO ({}): {} JUEGOS PARA ARREGLAR (EN GRIS)", "MAME {} にアップデート：なおすゲーム {}こ（グレー）"),
    (" (+{} MORE)", " (+{} AUTRES)", " (+{} MÁS)", "（ほか{}こ）"),
    ("ALL GOOD! IKUZO!", "TOUT EST BON ! IKUZO !", "¡TODO BIEN! ¡IKUZO!", "ばっちり！いくぞ！"),
    ("SOME GAMES NEED FIXING...", "DES JEUX SONT À RÉPARER...", "HAY JUEGOS QUE ARREGLAR...", "なおすゲームがあるよ..."),
    ("THIS ONE NEEDS FIXING...", "CELUI-LÀ EST À RÉPARER...", "ESTE HAY QUE ARREGLARLO...", "これはなおさなきゃ..."),
];

fn index(lang: Lang) -> &'static HashMap<&'static str, &'static str> {
    static MAPS: OnceLock<[HashMap<&'static str, &'static str>; 3]> = OnceLock::new();
    let maps = MAPS.get_or_init(|| {
        let mut maps = [HashMap::new(), HashMap::new(), HashMap::new()];
        for &(en, fr, es, ja) in TABLE {
            maps[0].insert(en, fr);
            maps[1].insert(en, es);
            maps[2].insert(en, ja);
        }
        maps
    });
    match lang {
        Lang::Fr => &maps[0],
        Lang::Es => &maps[1],
        _ => &maps[2],
    }
}

/// The translation of an English interface string, or the string itself.
pub fn lookup(lang: Lang, english: &str) -> std::borrow::Cow<'_, str> {
    if lang == Lang::En {
        return english.into();
    }
    index(lang).get(english).map_or(english, |text| *text).into()
}

/// Translate an English interface string.
pub fn tr(lang: Lang, english: &str) -> String {
    if lang == Lang::En {
        return english.to_owned();
    }
    if let Some(text) = index(lang).get(english) {
        return (*text).to_owned();
    }
    // Messages built elsewhere with values in them ("SETUP SAVED: X"):
    // find the template they came from.
    let column = match lang {
        Lang::Fr => 1,
        Lang::Es => 2,
        _ => 3,
    };
    let mut best: Option<(&str, Vec<&str>)> = None;
    for row in TABLE {
        let template = row.0;
        if !template.contains("{}") || best.as_ref().is_some_and(|(found, _)| found.len() >= template.len()) {
            continue;
        }
        if let Some(values) = fill(template, english) {
            best = Some((template, values));
        }
    }
    let Some((template, values)) = best else { return english.to_owned() };
    let row = TABLE.iter().find(|row| row.0 == template).expect("template comes from the table");
    let mut text = [row.0, row.1, row.2, row.3][column].to_owned();
    for value in values {
        text = text.replacen("{}", value, 1);
    }
    text
}

/// The values a message puts in a template's {} slots, if it fits.
fn fill<'a>(template: &str, text: &'a str) -> Option<Vec<&'a str>> {
    let parts: Vec<&str> = template.split("{}").collect();
    let mut rest = text.strip_prefix(parts[0])?;
    let mut values = Vec::new();
    for (index, part) in parts.iter().enumerate().skip(1) {
        if index == parts.len() - 1 {
            let value = rest.strip_suffix(part)?;
            values.push(value);
            rest = "";
        } else {
            let at = if part.is_empty() { return None } else { rest.find(part)? };
            values.push(&rest[..at]);
            rest = &rest[at + part.len()..];
        }
    }
    (rest.is_empty() && values.iter().all(|value| !value.is_empty())).then_some(values)
}

/// Translate a template and put `value` where "{}" is.
pub fn trf(lang: Lang, english: &str, value: impl std::fmt::Display) -> String {
    tr(lang, english).replacen("{}", &value.to_string(), 1)
}

/// Words the in-game script shows, translated: (English, translation).
/// Japanese stays English in game, MAME's built-in font has no kana.
pub fn game_words(lang: Lang) -> Vec<(&'static str, &'static str)> {
    const WORDS: &[&str] = &[
        "HOW TO PLAY", "MOVE", "ARROW KEYS", "START", "START (FREE PLAY)", "INSERT COIN", "PAUSE", "SCREENSHOT",
        "HOLD", "BACK TO GAMES", "KEEP HOLDING TO EXIT", "ANY BUTTON HIDES THIS", "BUTTON 1", "BUTTON 2",
        "BUTTON 3", "BUTTON 4", "BUTTON 5", "BUTTON 6", "HOLD START + COIN", "HOLD START + SELECT",
        "BACK TO GAMES (PAD)", "HOLD START + COIN: BACK TO GAMES", "HOLD START + SELECT: BACK TO GAMES",
    ];
    if matches!(lang, Lang::En | Lang::Ja) {
        return Vec::new();
    }
    WORDS.iter().filter_map(|word| index(lang).get(word).map(|text| (*word, *text))).collect()
}

/// The system's preferred language, when it is one Insert Pizza speaks.
pub fn system() -> Lang {
    let mut count = 0;
    // SAFETY: SDL returns an array of `count` locale pointers that we free.
    unsafe {
        let locales = sdl3::sys::locale::SDL_GetPreferredLocales(&mut count);
        if !locales.is_null() {
            let mut found = None;
            for index in 0..count.max(0) as usize {
                let locale = *locales.add(index);
                if locale.is_null() || (*locale).language.is_null() {
                    continue;
                }
                let code = std::ffi::CStr::from_ptr((*locale).language).to_string_lossy();
                if let Some(lang) = Lang::from_code(&code) {
                    found = Some(lang);
                    break;
                }
            }
            sdl3::sys::stdinc::SDL_free(locales.cast());
            if let Some(lang) = found {
                return lang;
            }
        }
    }
    std::env::var("LANG").ok().and_then(|lang| Lang::from_code(&lang)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translates_messages_with_values() {
        assert_eq!(tr(Lang::Fr, "SETUP SAVED: MY SETUP.INSERTPIZZA"), "CONFIG SAUVÉE : MY SETUP.INSERTPIZZA");
        assert_eq!(
            tr(Lang::Es, "NEW GAME FILES: 3! CHECKING... (2 SKIPPED)"),
            "JUEGOS NUEVOS: 3! COMPROBANDO... (2 OMITIDOS)"
        );
        assert_eq!(tr(Lang::Fr, "NEW GAME FILES: 3! CHECKING..."), "NOUVEAUX JEUX : 3 ! VÉRIFICATION...");
        assert_eq!(tr(Lang::Ja, "SOMETHING ELSE"), "SOMETHING ELSE");
    }

    #[test]
    fn translates_with_english_fallback() {
        assert_eq!(tr(Lang::Fr, "PLAY"), "JOUER");
        assert_eq!(tr(Lang::Ja, "PLAY"), "あそぶ");
        assert_eq!(tr(Lang::Es, "not translated"), "not translated");
        assert_eq!(trf(Lang::Fr, "{} FOUND", 12), "12 TROUVÉS");
        assert_eq!(Lang::from_code("fr-FR"), Some(Lang::Fr));
        // Every row is complete.
        for (en, fr, es, ja) in TABLE {
            assert!(!fr.is_empty() && !es.is_empty() && !ja.is_empty(), "{en}");
        }
    }
}
