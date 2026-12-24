#!/bin/sh
# O app num Sway headless, mexido pelo mouse: cada ajuste tem de chegar ao 40-sway-tweaks.conf e ao Sway.
# Roda dentro de um contêiner descartável com sway, grim, wtype e um cliente do zwlr_virtual_pointer_v1:
#   docker run --rm -v <bin>:/t/sway-tweaks:ro -v <vpointer>:/t/vp:ro -v <saída>:/out <imagem> sh /src/tests/headless.sh
# As posições dos cliques são as da tela de 1280x800 com o tema e as fontes da imagem de teste
# (swaydesk-smoke:debian13); /out recebe os prints de cada passo e o log.
set -u
# Nunca a sessão de quem roda: sem o barramento dele, o GApplication não acha a instância de verdade
unset DBUS_SESSION_BUS_ADDRESS WAYLAND_DISPLAY SWAYSOCK I3SOCK DISPLAY
export WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 WLR_RENDERER=pixman
out=${OUT:-/out}
fresh_home() { export HOME=$(mktemp -d); ours=$HOME/.config/sway/config.d/40-sway-tweaks.conf; }
fresh_home
fails=0
pass() { echo "PASS: $1"; }
fail() { echo "FAIL: $1"; fails=$((fails + 1)); }
check() { # check NOME comando...
    name=$1; shift
    if "$@"; then pass "$name"; else fail "$name"; fi
}
vp() { /t/vp --size 1280x800 "$@"; sleep 1.5; }
# clicks N X Y [MS]: N cliques no ritmo de uma pessoa (MS entre eles, 60 por padrão). Colados, sem a pausa, o
# GTK perde os que vêm depois de o controle sair do limite (o 100% ou o mínimo)
clicks() {
    n=$1 x=$2 y=$3 gap=${4:-60}; set --
    for i in $(seq "$n"); do set -- "$@" click sleep "$gap"; done
    vp move "$x" "$y" "$@"
}
# O wtype perde a primeira tecla de cada chamada (o mapa de teclas ainda chegando): um End antes do texto
type_text() { wtype -k End "$1"; sleep 0.5; }
shot() { grim "$out/$1.png"; }

# A janela pode demorar numa máquina ocupada; depois dela, a primeira leitura do config
window() {
    for i in $(seq 75); do swaymsg -t get_tree | grep -q '"app_id": "io.github.nielsonrolim.SwayTweaks"' && break; sleep 0.2; done
    sleep 2
}
# Um Sway (com os argumentos dados) e o app nele; stop fecha os dois e limpa o runtime
start() {
    # Uma pasta de runtime por sessão: nada da anterior (socket, lock) fica no caminho
    export XDG_RUNTIME_DIR=$(mktemp -d)
    # O Sway usa o SWAYSOCK do ambiente quando esse arquivo não existe: o da sessão anterior apontaria para a
    # pasta já apagada, e o socket não abriria
    unset SWAYSOCK
    echo "=== sway $*" >>"$out/sway.log"
    sway "$@" >>"$out/sway.log" 2>&1 &
    sway_pid=$!
    # O socket deste Sway, pelo PID: o de uma sessão anterior do teste pode ter ficado na pasta
    s=$XDG_RUNTIME_DIR/sway-ipc.$(id -u).$sway_pid.sock
    for i in $(seq 100); do [ -S "$s" ] && break; sleep 0.2; done
    export SWAYSOCK=$s WAYLAND_DISPLAY=$(ls "$XDG_RUNTIME_DIR" | grep -x 'wayland-[0-9]*' | tail -1)
    swaymsg -q "output * mode 1280x800"
    /t/sway-tweaks >>"$out/app.log" 2>&1 &
    app_pid=$!
    window
}
stop() {
    kill "$app_pid" "$sway_pid" 2>/dev/null
    wait "$app_pid" "$sway_pid" 2>/dev/null
    rm -rf "$XDG_RUNTIME_DIR"
}
start
shot 1-plain-sway

# 1. Sway puro: a faixa oferece a linha de include; o clique acrescenta e recarrega
check "the app creates its own file" test -f "$ours"
vp move 134 124 click
sleep 2
check "the include line goes at the end of the user's config" sh -c "tail -1 '$HOME/.config/sway/config' | grep -qx 'include ~/.config/sway/config.d/\*'"
shot 2-included

# 2. A borda das janelas lado a lado: + na espessura
vp move 1241 82 click
check "the border is saved" grep -qx 'default_border normal 3' "$ours"
check "the border applies at once" sh -c 'swaymsg -t get_tree | grep -q "\"current_border_width\": 3"'

# O Restaurar aparece com a primeira mudança: o controle não pode sair de baixo do ponteiro parado
vp click
check "a second click with the pointer still adds one more" grep -qx 'default_border normal 4' "$ours"
shot 2-second-click

# O mesmo com um ponteiro só, parado, num ajuste que não mexe na janela do app: sem um movimento do Sway, o GTK só
# acha o controle se ele não tiver ficado insensível durante a gravação. (Cada vp cria um ponteiro novo, que já é um
# movimento; mudar a borda da própria janela também.)
/t/vp --size 1280x800 move 1241 128 sleep 300 click sleep 1500 click sleep 1500 click sleep 1500 click sleep 1500
check "four clicks with one still pointer all count" grep -qx 'default_floating_border normal 6' "$ours"
shot 2-still-pointer
# No ritmo da espera do app (400 ms), a gravação de um clique termina no meio do seguinte: o controle não pode voltar
# ao valor gravado. Uma falha aqui pode não se repetir a cada vez
/t/vp --size 1280x800 move 1241 128 sleep 300 $(for i in 1 2 3 4 5 6 7 8 9 10; do echo click sleep 380; done)
sleep 1.5
check "clicks at the pace of the saves all count" grep -qx 'default_floating_border normal 16' "$ours"

# 3. Espaçamentos: + entre janelas, depois restaurar
vp move 37 108 click
vp move 1240 82 click
check "the inner gap is saved" grep -qx 'gaps inner 1' "$ours"
shot 3-gaps
# O Restaurar fica à esquerda do controle
vp move 1119 82 click
check "restore removes the line" sh -c "! grep -q '^gaps' '$ours'"

# 4. Áreas de trabalho: o vai e volta e uma regra de flutuar
vp move 94 184 click
vp move 1233 125 click
check "back and forth is saved" grep -qx 'workspace_auto_back_and_forth yes' "$ours"
vp move 700 248 click
type_text 'foot.test-1'
vp move 1229 248 click
check "the float rule is saved anchored" grep -qx 'for_window \[app_id="^foot\[.\]test-1\$"\] floating enable' "$ours"
shot 4-float-rule

# 5. Um valor que não é app_id não vira linha (a regra do passo 4 desceu a entrada)
vp move 700 307 click
type_text 'x"] exec touch /tmp/pwned; [app_id="y'
vp move 1229 307 click
check "an injected app_id is refused" sh -c "! grep -q pwned '$ours' && [ ! -e /tmp/pwned ]"
shot 5-refused

# 6. Tirar a regra: o app pergunta antes do reload que isso pede
vp move 1238 258 click
shot 6-confirm
check "removing asks first" grep -q 'app_id="^foot\[.\]test-1\$"' "$ours"
vp move 774 454 click
sleep 1
check "removing after the answer takes the rule out" sh -c "! grep -q for_window '$ours'"
check "Sway still has the other settings after the reload" sh -c 'swaymsg -t get_tree | grep -q "\"current_border_width\": 4"'

# 6b. Mouse e touchpad: + na rolagem do mouse, e o valor chega ao Sway
vp move 94 260 click
shot 6b-input
vp move 1241 118 click
vp move 1241 252 click
check "the pointer speed starts at the device's own" grep -qx 'input type:pointer pointer_accel 0.1' "$ours"
check "the scrolling speed is saved" grep -qx 'input type:pointer scroll_factor 1.1' "$ours"
check "Sway accepts the file with the input line" sway -C -c "$HOME/.config/sway/config"
shot 6b-input-after

# 6c. Teclado: sem a Central do Swaydesk, também os layouts e a repetição
vp move 94 222 click
shot 6c-keyboard
pick() { sleep 0.5; wtype -s 300 "$@"; sleep 2; }
vp move 1200 312 click
pick -k Down -k Down -k Return
check "Caps Lock as Esc is saved" grep -qx 'input type:keyboard xkb_options "caps:escape"' "$ours"
vp move 1220 358 click
pick -k Down -k Return
check "the Compose key keeps the Caps Lock choice" grep -qx 'input type:keyboard xkb_options "caps:escape,compose:ralt"' "$ours"
shot 6c-options
vp move 1220 128 click
sleep 0.5; type_text 'Portuguese (Brazil)'
shot 6c-search
pick -k Down -k Return
shot 6c-layouts
check "the second layout joins the system's" sh -c "grep -qx 'input type:keyboard xkb_layout \"us,br\"' '$ours' && grep -qx 'input type:keyboard xkb_variant \",\"' '$ours'"
vp move 1240 220 click
check "the repeat delay is saved" grep -q '^input type:keyboard repeat_delay 60[01]$' "$ours"
check "Sway accepts the file with the keyboard lines" sway -C -c "$HOME/.config/sway/config"

echo "--- 40-sway-tweaks.conf"; cat "$ours"
stop

# 6d. Com a Central do Swaydesk instalada, só o Caps Lock e a Compose; e quando ela já gravou o xkb_options, o app
# mostra o valor dela sem deixar mudar
fresh_home
mkdir -p "$HOME/bin" "${ours%/*}"
printf '#!/bin/sh\n' >"$HOME/bin/swaydesk-settings"; chmod +x "$HOME/bin/swaydesk-settings"
cp /etc/sway/config "$HOME/.config/sway/config"
echo 'input type:keyboard xkb_options grp:alt_shift_toggle,caps:none' >>"$HOME/.config/sway/config"
echo 'include ~/.config/sway/config.d/*' >>"$HOME/.config/sway/config"
old_path=$PATH; PATH=$HOME/bin:$PATH
start
vp move 94 222 click
shot 6d-with-settings
# Pelo ponteiro: a seta para cima não parte do item marcado
vp move 1220 82 click
vp move 1200 202 click
sleep 1
check "a choice keeps the user's other options" grep -qx 'input type:keyboard xkb_options "grp:alt_shift_toggle,caps:escape"' "$ours"
shot 6d-changed
vp move 1220 82 click
vp move 1200 237 click
sleep 1
check "the config's own choice leaves no line of the app" sh -c "! grep -q xkb_options '$ours'"
vp move 1220 82 click
vp move 1200 202 click
sleep 1
stop
# O arquivo do app de antes da Central: o restaurar não aparece, e nada muda nele
before=$(cat "$ours")
# (um valor diferente do nosso: igual, o botão não apareceria de todo jeito)
echo 'input type:keyboard xkb_options "caps:none,compose:menu"' >"${ours%/*}/80-input.conf"
start
vp move 94 222 click
shot 6d-set-in-settings
# Onde o restaurar ficaria; depois a lista, que não abre (e a seta então troca de página)
vp move 1165 82 click
shot 6d-no-restore
vp move 1200 82 click
pick -k Down -k Return
check "what Settings has set isn't written by the app" [ "$before" = "$(cat "$ours")" ]
stop
PATH=$old_path

# 6b. Um clique antes da primeira leitura: os controles ainda mostram o que o GTK põe neles, e gravar dali trocaria a
# borda do usuário. Um FIFO no lugar do arquivo do app segura essa leitura (o config não o inclui: o Sway não espera)
fresh_home
mkdir -p "${ours%/*}" && mkfifo "$ours"
start
/t/vp --size 1280x800 move 1241 240 sleep 300 click sleep 800
shot 6b-before-the-first-read
timeout 5 sh -c ": >'$ours'" || fail "the first read was waiting for the FIFO"
sleep 2
check "a click before the first read saves nothing" sh -c "[ -p '$ours' ] || ! grep -q border '$ours'"
shot 6b-after
stop

# 7. Sway aberto com -c: a linha vai para esse arquivo, e nada de ~/.config/sway/config
fresh_home
mkdir -p "$HOME/dots"
cp /etc/sway/config "$HOME/dots/sway.conf"
start -c "$HOME/dots/sway.conf"
shot 7-sway-c
vp move 134 124 click
sleep 2
check "with sway -c the include goes into that file" sh -c "tail -1 '$HOME/dots/sway.conf' | grep -qx 'include ~/.config/sway/config.d/\*'"
check "with sway -c no other config is created" test ! -e "$HOME/.config/sway/config"
# Depois do reload, o Sway lê o arquivo do app: a borda + do topo da página (sem a faixa) já grava e aplica
vp move 1241 82 click
check "with sway -c the app's file is read after the include" sh -c 'swaymsg -t get_tree | grep -q "\"current_border_width\": 3"'
shot 7-sway-c-after
# Duas mudanças seguidas: a segunda espera a gravação da primeira, e o arquivo fica com as duas
# Um ponteiro só: com dois, um logo depois do outro, o segundo clique às vezes se perdia numa máquina ocupada
/t/vp --size 1280x800 move 1241 82 click move 1241 128 click
sleep 4
check "two changes in a row both stay in the file" sh -c "grep -qx 'default_border normal 4' '$ours' && grep -qx 'default_floating_border normal 3' '$ours'"
shot 7-two-changes
stop

# 9. Sway aberto com -c num arquivo do sistema: a linha iria para um arquivo que este Sway não lê; só mostra
fresh_home
start -c /etc/sway/config
shot 9-sway-c-etc
vp move 134 124 click
sleep 2
check "with sway -c /etc/... nothing is written outside the app's file" test ! -e "$HOME/.config/sway/config"
stop

# 8. O config do i3 (lido pelo Sway sem um config próprio): só mostra a linha, não grava nada
fresh_home
mkdir -p "$HOME/.i3"
cp /etc/sway/config "$HOME/.i3/config"
before=$(md5sum <"$HOME/.i3/config")
start
shot 8-i3-config
vp move 134 124 click
sleep 2
check "an i3 config is left alone" sh -c "[ \"\$(md5sum <'$HOME/.i3/config')\" = '$before' ] && [ ! -e '$HOME/.config/sway/config' ]"
stop

# 11. Uma gravação lenta (o sway -C de uma máquina ocupada): o que se muda durante ela também conta
fresh_home
mkdir -p "$HOME/.config/sway" "$HOME/bin"
cp /etc/sway/config "$HOME/.config/sway/config"
real=$(command -v sway)
printf '#!/bin/sh\ncase " $* " in *" -C "*) sleep 1.2 ;; esac\nexec %s "$@"\n' "$real" >"$HOME/bin/sway"
chmod +x "$HOME/bin/sway"
PATH=$HOME/bin:$PATH
start
# A faixa do include: clicada com a borda ainda gravando, ela espera e acrescenta a linha
one() { /t/vp --size 1280x800 "$@"; }
one move 1241 176 sleep 300 click sleep 700 move 134 124 sleep 200 click sleep 200
sleep 5
check "the include line asked for during a save is added" sh -c "tail -1 '$HOME/.config/sway/config' | grep -qx 'include ~/.config/sway/config.d/\*'"
shot 11-include-during-a-save
# Dois ajustes, o segundo mudado com o primeiro gravando
one move 1241 82 sleep 300 click sleep 1000 click sleep 1000 click sleep 100 move 1241 128 sleep 100 click sleep 100 click
sleep 4
check "clicks on two settings during slow saves all count" sh -c "grep -qx 'default_border normal 6' '$ours' && grep -qx 'default_floating_border normal 4' '$ours'"
shot 11-two-settings
# Fechar com uma gravação em curso e outra mudança à espera
one move 1241 128 sleep 300 click sleep 700 click sleep 100
swaymsg -q '[app_id="io.github.nielsonrolim.SwayTweaks"] kill'
sleep 4
check "a change made just before closing is saved" grep -qx 'default_floating_border normal 6' "$ours"
check "the app ends after that save" sh -c "! kill -0 $app_pid 2>/dev/null || grep -q 'State:.Z' /proc/$app_pid/status"
stop
PATH=${PATH#*:}

# 10. Organização automática no Sway puro: Espiral e depois Nenhuma, na mesma janela. O autotiling falso demora
# para virar "autotiling" (como o Python começando): o app tem de achá-lo ao parar, não no retrato de antes
fresh_home
mkdir -p "$HOME/.config/sway" "$HOME/bin"
cp /etc/sway/config "$HOME/.config/sway/config"
echo 'include ~/.config/sway/config.d/*' >>"$HOME/.config/sway/config"
printf '#!/bin/bash\nsleep 1\nexec -a autotiling sleep 100000\n' >"$HOME/bin/autotiling"
chmod +x "$HOME/bin/autotiling"
PATH=$HOME/bin:$PATH
start
vp move 94 184 click
vp move 1220 166 click
vp move 1218 251 click
sleep 3
check "Spiral starts one autotiling" sh -c "[ \$(pgrep -u $(id -u) -f '^autotiling' | wc -l) = 1 ] && grep -qx 'exec autotiling' '$ours'"
shot 10-spiral
# As áreas de trabalho: desligar "em todas" começa com a 1; marcar a 3 reinicia com a lista nova
vp move 1234 208 click
sleep 3
check "turning every workspace off keeps it to workspace 1" sh -c "grep -qx 'exec autotiling -w 1' '$ours' && [ \$(pgrep -u $(id -u) -f '^autotiling' | wc -l) = 1 ]"
shot 10-listed
# A única marcada não se desmarca: a lista vazia valeria em todas, o contrário do pedido
vp move 216 241 click
sleep 3
check "the only ticked workspace cannot be unticked" grep -qx 'exec autotiling -w 1' "$ours"
vp move 300 241 click
sleep 3
check "ticking workspace 3 restarts with both" sh -c "grep -qx 'exec autotiling -w 1 3' '$ours' && [ \$(pgrep -u $(id -u) -f '^autotiling' | wc -l) = 1 ]"
vp move 1220 166 click
vp move 1218 216 click
sleep 3
check "None, in the same window, stops it" sh -c "[ \$(pgrep -u $(id -u) -f '^autotiling' | wc -l) = 0 ] && ! grep -q '^exec' '$ours'"
shot 10-auto
pkill -u "$(id -u)" -f '^autotiling'
stop
# Principal e pilha (um swaydesk-main-stack falso) entra no lugar da Espiral
printf '#!/bin/bash\nexec -a swaydesk-main-stack sleep 100000\n' >"$HOME/bin/swaydesk-main-stack"
chmod +x "$HOME/bin/swaydesk-main-stack"
start
vp move 94 184 click
vp move 1220 166 click
vp move 1218 251 click
sleep 3
vp move 1220 166 click
shot 10-tools
vp move 1218 286 click
sleep 3
check "Main and stack replaces our spiral" sh -c "grep -qx 'exec swaydesk-main-stack' '$ours' && [ \$(pgrep -u $(id -u) -f '^autotiling' | wc -l) = 0 ] && [ \$(pgrep -u $(id -u) -f '^swaydesk-main-stack' | wc -l) = 1 ]"
shot 10-main-stack
pkill -u "$(id -u)" -f '^(autotiling|swaydesk-main-stack)'
stop
PATH=${PATH#*:}

# 11. Atalhos: a combinação apertada no app vira um bindsym, e apertá-la depois roda o comando
fresh_home
mkdir -p "$HOME/.config/sway/config.d"
cp /etc/sway/config "$HOME/.config/sway/config"
echo 'include ~/.config/sway/config.d/*' >>"$HOME/.config/sway/config"
# O --no-warn: sem ele, trocar um atalho do config principal abre a faixa de aviso do Sway
echo 'bindsym --no-warn Mod4+w exec true' >"$HOME/.config/sway/config.d/99-local.conf"
press() { wtype -s 300 "$@"; sleep 1; }
start
vp move 94 298 click
vp move 770 114 click
press -M logo -M shift -k t -m shift -m logo
vp move 770 206 click
type_text 'touch /tmp/k1 $HOME/k2'
vp move 1230 252 click
shot 11-shortcut
check "the shortcut is saved with the shell's \$ kept" grep -qxF 'bindsym --no-warn Mod4+Shift+t exec touch /tmp/k1 $$HOME/k2' "$ours"
press -M logo -M shift -k t -m shift -m logo
check "pressing it runs the command" test -e /tmp/k1 -a -e "$HOME/k2"

# Uma combinação que o 99-local.conf define: não grava, porque a de lá venceria
vp move 770 166 click
press -M logo -k w -m logo
vp move 770 258 click
type_text 'touch /tmp/k4'
vp move 1230 304 click
shot 11-later-file-wins
check "keys set in a later file are refused" sh -c "! grep -q 'Mod4+w' '$ours'"

# Uma que a pessoa pôs lá com a janela já aberta: o app lê o config de novo antes de gravar
echo 'bindsym Mod4+z exec true' >>"$HOME/.config/sway/config.d/99-local.conf"
vp move 770 166 click
press -M logo -k z -m logo
vp move 1230 304 click
sleep 1
shot 11-set-meanwhile
check "keys set there with the window open are refused too" sh -c "! grep -q 'Mod4+z' '$ours'"

# Tirar vale na hora
rm -f /tmp/k1
vp move 1239 85 click
press -M logo -M shift -k t -m shift -m logo
check "a removed shortcut stops at once" sh -c "! grep -q bindsym '$ours' && [ ! -e /tmp/k1 ]"

# Uma do config principal (Mod4+d, o menu): o app a captura sem abrir o menu, e pergunta antes de trocar
vp move 770 114 click
press -M logo -k d -m logo
vp move 770 206 click
# O campo ainda tem o comando recusado: apaga antes, porque o End do type_text desfaz uma seleção
wtype -k End -M ctrl -k a -m ctrl -k BackSpace; sleep 0.5
type_text "sh -c 'touch /tmp/k3; true'"
vp move 1230 252 click
shot 11-replace
check "keys already in use ask first" sh -c "! grep -q bindsym '$ours'"
press -k Return
check "Enter alone replaces nothing" sh -c "! grep -q bindsym '$ours'"
vp move 1230 252 click
vp move 725 445 click
check "the answer saves it" grep -qxF "bindsym --no-warn Mod4+d exec sh -c 'touch /tmp/k3; true'" "$ours"
shot 11-replaced
swaymsg -q reload
sleep 2
press -M logo -k d -m logo
check "a quoted command runs whole after the reload" test -e /tmp/k3
stop

# 12. A barra do Sway: o bloco `bar bar-0` do app muda a barra do config, sem abrir outra
bar_has() { swaymsg -r -t get_bar_config bar-0 | grep -q "$1"; }
# O botão da área 1, no canto da barra em cima: o que está desenhado, não o que o Sway diz
corner() { grim -g '0,0 21x23' - | md5sum; }
fresh_home
mkdir -p "$HOME/.config/sway/config.d"
cp /etc/sway/config "$HOME/.config/sway/config"
echo 'include ~/.config/sway/config.d/*' >>"$HOME/.config/sway/config"
start
vp move 94 336 click
shot 12-bar
before=$(corner)
vp move 1235 216 click
sleep 1
check "the workspace buttons go away" bar_has '"workspace_buttons": false'
check "the bar is drawn without them at once" [ "$(corner)" != "$before" ]
vp move 1150 297 click
shot 12-tray-open
vp move 1150 417 click
sleep 1
shot 12-tray
check "the tray goes to one screen" grep -qx '    tray_output HEADLESS-1' "$ours"
vp move 1227 83 click
vp move 1227 168 click
sleep 1
shot 12-bottom
check "the bar's settings are saved in one block" sh -c "tr -d '\n' <'$ours' | grep -qF 'bar bar-0 {    position bottom    workspace_buttons no    tray_output *    tray_output HEADLESS-1}'"
# A posição só vale ao recarregar: o botão da faixa
vp move 1215 70 click
sleep 3
shot 12-reloaded
check "the reload moves the bar" [ "$(grim -g '600,790 1x1' -t ppm - | tail -c 3 | od -An -tx1 | tr -d ' ')" = 323232 ]
check "there is still one bar" [ "$(swaymsg -r -t get_bar_config | tr -d ' \n')" = '["bar-0"]' ]
check "the user's own status command stays" bar_has 'while date'
# Com a barra embaixo, a janela sobe 24. O restaurar fica antes do ajuste
vp move 1180 198 click
sleep 1
shot 12-restored
check "restoring the buttons takes the line out" sh -c "! grep -q workspace_buttons '$ours'"
check "restoring the buttons brings them back at once" bar_has '"workspace_buttons": true'
stop

# 13. A barra saiu do config: o bloco do app abriria outra, e a página oferece tirá-lo
sed -i '/^bar {/,/^}/d' "$HOME/.config/sway/config"
start
vp move 94 312 click
shot 13-orphan
vp move 276 90 click
sleep 1
shot 13-removed
check "the settings of a bar that is gone can be removed" sh -c "! grep -q '^bar' '$ours'"
stop

# 13b. A barra passou para depois do nosso arquivo, com ajustes já gravados: a página diz isso, e ainda os tira
printf 'include ~/.config/sway/config.d/*\nbar {\n position top\n}\n' >"$HOME/.config/sway/config"
printf 'bar bar-0 {\n    mode hide\n}\n' >>"$ours"
start
vp move 94 336 click
shot 13b-after
vp move 276 114 click
sleep 1
shot 13b-removed
check "the settings can be removed when the bar comes after them" sh -c "! grep -q '^bar' '$ours'"
stop

# 14. Duas barras: só o aviso, e nenhum controle grava
printf 'bar {\n position top\n}\nbar {\n position bottom\n}\ninclude ~/.config/sway/config.d/*\n' >"$HOME/.config/sway/config"
start
vp move 94 336 click
shot 14-two-bars
vp move 1227 83 click
vp move 1227 168 click
check "with two bars nothing is written" sh -c "! grep -q '^bar' '$ours'"
stop

# 15. Opacidade das janelas: o próprio app é a janela medida, num ponto vazio da página (700,720). O fundo
# claro dele (246) sobre a tela preta dá 221 ou 222 com 90%. Reaberto, ele é uma janela nova: vale a regra.
fresh_home
mkdir -p "$HOME/.config/sway"
cp /etc/sway/config "$HOME/.config/sway/config"
echo 'include ~/.config/sway/config.d/*' >>"$HOME/.config/sway/config"
start
red() { grim -g "700,720 1x1" -t ppm - | tail -c 3 | od -An -tu1 | awk '{print $1}'; }
seen() { r=$(red); [ "$r" -ge "$1" ] && [ "$r" -le "$2" ]; }
reopen() { kill "$app_pid"; wait "$app_pid" 2>/dev/null; /t/sway-tweaks >>"$out/app.log" 2>&1 & app_pid=$!; window; }
check "an app window starts opaque" seen 244 248
clicks 10 1207 266 # o - do controle: 90
check "the opacity is saved" grep -qx 'for_window \[all\] opacity 0.90' "$ours"
check "the opacity applies to an open window" seen 220 223
reopen
check "the opacity applies to a new window without a reload" seen 220 223
clicks 5 1241 266 # o +: 95
clicks 5 1207 266 # o -: 90 de novo, a mesma regra que o Sway já tem
reopen
check "going back to an earlier value applies to a new window" seen 220 223
vp move 1192 372 click # "Open windows"
shot 15-open-windows
vp move 1192 416 click # o único nome do menu, o do próprio app
check "a window picked from the list is saved as opaque" grep -qx 'for_window \[app_id="^io\[.\]github\[.\]nielsonrolim\[.\]SwayTweaks\$"\] opacity 1.00' "$ours"
check "it turns opaque at once" seen 244 248
reopen
check "it opens opaque" seen 244 248
shot 15-opaque
vp move 1238 375 click # o - do nome na lista
check "out of the list it follows the others again" seen 220 223
reopen
check "and so does its next window" seen 220 223
vp move 1118 266 click # restaurar
check "restore takes the rule out" sh -c "! grep -q for_window '$ours'"
check "restore makes the windows opaque" seen 244 248
stop

# 15b. A opacidade numa gravação lenta (como no 11): os cliques feitos durante ela também contam
fresh_home
mkdir -p "$HOME/.config/sway" "$HOME/bin"
cp /etc/sway/config "$HOME/.config/sway/config"
echo 'include ~/.config/sway/config.d/*' >>"$HOME/.config/sway/config"
sway=$(command -v sway)
printf '#!/bin/sh\ncase " $* " in *" -C "*) sleep 0.8 ;; esac\nexec %s "$@"\n' "$sway" >"$HOME/bin/sway"
chmod +x "$HOME/bin/sway"
PATH=$HOME/bin:$PATH
start
clicks 4 1207 266 1000
sleep 2
check "clicks during a slow save count" grep -qx 'for_window \[all\] opacity 0.96' "$ours"
shot 15b-slow-save
stop
PATH=${PATH#*:}

# 16. O config já tem uma opacidade para todas as janelas, abaixo do mínimo do app: 246 a 70% dá 172
fresh_home
mkdir -p "$HOME/.config/sway/config.d"
cp /etc/sway/config "$HOME/.config/sway/config"
printf '%s\n' 'for_window [app_id=".*"] opacity 0.7' 'include ~/.config/sway/config.d/*' >>"$HOME/.config/sway/config"
echo 'for_window [app_id="mpv"] opacity 0.5' >"$HOME/.config/sway/config.d/99-local.conf"
start
check "the config's own opacity is in effect" seen 170 174
shot 16-config-70
vp move 1241 266 click # o +: do 70 do config para o mínimo do app
check "the first step goes to the app's minimum" grep -qx 'for_window \[all\] opacity 0.80' "$ours"
clicks 10 1241 266
clicks 10 1241 266
check "100% is saved over the config's rule" grep -qx 'for_window \[all\] opacity 1.00' "$ours"
reopen
check "100% wins over the config's rule in a new window" seen 244 248
vp move 600 372 click
type_text 'mpv'
vp move 1089 372 click
check "an app typed by hand is saved" grep -q 'app_id="^mpv\$"' "$ours"
shot 16-conflict # o aviso: o 99-local.conf muda o mpv depois
vp move 1118 266 click # restaurar: volta o 70% do config
check "restore brings the config's own opacity back" seen 170 174
stop

echo "failures: $fails"
[ "$fails" -eq 0 ]
