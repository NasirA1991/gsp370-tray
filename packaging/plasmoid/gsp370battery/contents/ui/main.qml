import QtQuick
import QtQuick.Layouts

import org.kde.kirigami as Kirigami
import org.kde.plasma.components as PlasmaComponents3
import org.kde.plasma.core as PlasmaCore
import org.kde.plasma.plasmoid
import org.kde.plasma.plasma5support as P5Support

PlasmoidItem {
    id: root

    property int percent: -1
    property bool busy: false
    property bool darkPanel: true
    property string linkState: "unknown"
    property string iconStyle: "digits"
    property string iconColor: "color"

    readonly property color labelColor: root.darkPanel ? "#f5f7fa" : "#1c1e22"
    readonly property bool hasError: linkState === "no-dongle" || linkState === "permission" || linkState === "error"
    readonly property bool showCompact: (linkState === "on" && percent >= 0) || hasError
    readonly property bool showDial: root.showCompact && root.linkState === "on" && root.percent >= 0 && root.iconStyle === "headset"
    readonly property string compactText: linkState === "on" && percent >= 0 ? percent + "%" : (hasError ? "!" : "")
    readonly property color dialInk: root.iconColor === "light" ? "#ffffff" : (root.iconColor === "dark" ? "#1a1a1a" : root.labelColor)
    readonly property color widgetTextColor: root.iconColor === "light" ? "#ffffff" : (root.iconColor === "dark" ? "#1a1a1a" : root.labelColor)
    readonly property color dialTrack: root.iconColor === "color" ? "#5d5d5d" : root.dialInk
    readonly property real dialTrackAlpha: root.iconColor === "color" ? 1.0 : 0.32
    readonly property int dialSize: Math.round(Kirigami.Units.iconSizes.smallMedium)
    readonly property int compactLeftPadding: root.showCompact ? Math.max(6, Math.round(Kirigami.Units.smallSpacing * 1.5)) : 0
    readonly property color dialAccent: {
        if (root.iconColor === "light") {
            return "#ffffff";
        }
        if (root.iconColor === "dark") {
            return "#1a1a1a";
        }
        if (root.percent <= 10) {
            return "#ff5c5c";
        }
        if (root.percent <= 20) {
            return "#ffb454";
        }
        if (root.percent <= 40) {
            return "#faba00";
        }
        return "#5ee08a";
    }

    Plasmoid.title: "GSP 370 Battery"
    Plasmoid.icon: "audio-headset"
    Plasmoid.backgroundHints: PlasmaCore.Types.NoBackground
    Plasmoid.status: showCompact ? PlasmaCore.Types.ActiveStatus : PlasmaCore.Types.PassiveStatus

    toolTipMainText: "GSP 370"
    toolTipSubText: root.stateText()

    onPercentChanged: dial.requestPaint()
    onIconStyleChanged: dial.requestPaint()
    onIconColorChanged: dial.requestPaint()
    onDarkPanelChanged: dial.requestPaint()
    onLinkStateChanged: dial.requestPaint()

    function stateText() {
        switch (root.linkState) {
        case "on":
            return root.percent >= 0 ? i18n("Battery: %1%", root.percent) : i18n("Connected");
        case "off":
            return i18n("Headset off");
        case "no-dongle":
            return i18n("Dongle not found");
        case "permission":
            return i18n("Serial permission denied");
        case "error":
            return i18n("Connection problem");
        default:
            return i18n("Starting…");
        }
    }

    function paintCup(ctx, centerX, centerY, halfW, halfH, radius) {
        const left = centerX - halfW;
        const top = centerY - halfH;
        const right = centerX + halfW;
        const bottom = centerY + halfH;
        ctx.beginPath();
        ctx.moveTo(left + radius, top);
        ctx.lineTo(right - radius, top);
        ctx.quadraticCurveTo(right, top, right, top + radius);
        ctx.lineTo(right, bottom - radius);
        ctx.quadraticCurveTo(right, bottom, right - radius, bottom);
        ctx.lineTo(left + radius, bottom);
        ctx.quadraticCurveTo(left, bottom, left, bottom - radius);
        ctx.lineTo(left, top + radius);
        ctx.quadraticCurveTo(left, top, left + radius, top);
        ctx.closePath();
        ctx.stroke();
    }

    function paintDial(ctx) {
        const size = root.dialSize;
        const center = size / 2;
        const ringRadius = size * 0.40;
        const ringWidth = Math.max(1.2, size * 0.055);

        ctx.clearRect(0, 0, size, size);
        ctx.lineCap = "butt";

        // Battery track and progress arc, matching the tray icon's dial.
        ctx.globalAlpha = root.dialTrackAlpha;
        ctx.strokeStyle = root.dialTrack;
        ctx.lineWidth = ringWidth;
        ctx.beginPath();
        ctx.arc(center, center, ringRadius, 0, Math.PI * 2);
        ctx.stroke();

        ctx.globalAlpha = 1.0;
        ctx.strokeStyle = root.dialAccent;
        ctx.beginPath();
        ctx.arc(center, center, ringRadius, -Math.PI / 2, -Math.PI / 2 + Math.PI * 2 * Math.max(0, Math.min(100, root.percent)) / 100);
        ctx.stroke();

        // Headphone glyph traced from the tray icon's reference proportions.
        const scale = 0.40 / 0.266;
        const bandRadius = size * 0.1386 * scale;
        const glyphWidth = Math.max(1.15, size * 0.0180 * scale * 2);
        const cupX = size * 0.1084 * scale;
        const cupY = size * 0.0895 * scale;
        const cupHalfW = size * 0.0543 * scale;
        const cupHalfH = size * 0.0741 * scale;
        const cupRadius = size * 0.0331 * scale;

        ctx.strokeStyle = root.dialInk;
        ctx.lineWidth = glyphWidth;
        ctx.lineCap = "round";
        ctx.beginPath();
        ctx.arc(center, center, bandRadius, Math.PI, Math.PI * 2);
        ctx.stroke();

        ctx.beginPath();
        ctx.moveTo(center - bandRadius, center);
        ctx.lineTo(center - bandRadius, center + cupY);
        ctx.moveTo(center + bandRadius, center);
        ctx.lineTo(center + bandRadius, center + cupY);
        ctx.stroke();

        root.paintCup(ctx, center - cupX, center + cupY, cupHalfW, cupHalfH, cupRadius);
        root.paintCup(ctx, center + cupX, center + cupY, cupHalfW, cupHalfH, cupRadius);
    }

    compactRepresentation: Item {
        implicitWidth: row.implicitWidth + root.compactLeftPadding
        implicitHeight: row.implicitHeight

        RowLayout {
            id: row
            anchors.left: parent.left
            anchors.leftMargin: root.compactLeftPadding
            anchors.verticalCenter: parent.verticalCenter
            width: implicitWidth
            height: implicitHeight
            spacing: root.showDial ? Math.max(2, Math.round(Kirigami.Units.smallSpacing / 2)) : 0

            Canvas {
                id: dial
                visible: root.showDial
                Layout.preferredWidth: root.dialSize
                Layout.preferredHeight: root.dialSize
                antialiasing: true
                onPaint: {
                    const ctx = getContext("2d");
                    root.paintDial(ctx);
                }
                onWidthChanged: requestPaint()
                onHeightChanged: requestPaint()
            }

            PlasmaComponents3.Label {
                id: label
                visible: root.showCompact && !root.showDial
                Layout.alignment: Qt.AlignVCenter
                text: root.compactText
                color: root.widgetTextColor
            }
        }

        MouseArea {
            anchors.fill: parent
            enabled: root.showCompact
            onClicked: root.refresh()
        }
    }

    fullRepresentation: Item {
        implicitWidth: Kirigami.Units.gridUnit * 8
        implicitHeight: Kirigami.Units.gridUnit * 3
        PlasmaComponents3.Label {
            anchors.centerIn: parent
            text: i18n("GSP 370: %1", root.stateText())
            color: root.widgetTextColor
        }
    }

    P5Support.DataSource {
        id: themeSource
        engine: "executable"
        connectedSources: []
        onNewData: (source, data) => {
            const output = String(data["stdout"] ?? "").trim();
            const channels = output.split(",").map(part => Number(part.trim()));
            if (channels.length >= 3 && channels.slice(0, 3).every(Number.isFinite)) {
                const luminance = 0.2126 * channels[0] + 0.7152 * channels[1] + 0.0722 * channels[2];
                root.darkPanel = luminance < 140;
            }
            themeSource.disconnectSource(source);
        }
    }

    P5Support.DataSource {
        id: batterySource
        engine: "executable"
        connectedSources: []
        onNewData: (source, data) => {
            let state = "unknown";
            let value = -1;
            String(data["stdout"] ?? "").split("\n").forEach(line => {
                const separator = line.indexOf("=");
                if (separator < 0) {
                    return;
                }
                const key = line.slice(0, separator).trim();
                const text = line.slice(separator + 1).trim();
                if (key === "state") {
                    state = text;
                } else if (key === "battery") {
                    const parsed = parseInt(text, 10);
                    if (Number.isFinite(parsed)) {
                        value = parsed;
                    }
                } else if (key === "icon_style") {
                    root.iconStyle = text === "headset" ? "headset" : "digits";
                } else if (key === "icon_color") {
                    root.iconColor = (text === "light" || text === "dark") ? text : "color";
                }
            });
            root.linkState = state;
            root.percent = state === "on" && value >= 0 && value <= 100 ? value : -1;
            root.busy = false;
            batterySource.disconnectSource(source);
        }
    }

    Timer {
        interval: 60000
        repeat: true
        running: true
        triggeredOnStart: true
        onTriggered: root.refresh()
    }

    Timer {
        interval: 300000
        repeat: true
        running: true
        onTriggered: root.refreshTheme()
    }

    Timer {
        id: commandWatchdog
        interval: 15000
        repeat: false
        running: root.busy
        onTriggered: root.busy = false
    }

    Component.onCompleted: {
        root.refreshTheme();
    }

    function refreshTheme() {
        themeSource.connectSource("kreadconfig6 --file kdeglobals --group Colors:Window --key BackgroundNormal");
    }

    function refresh() {
        if (root.busy) {
            return;
        }
        root.busy = true;
        batterySource.connectSource("sh -c 'for p in \"$HOME/.local/bin/gsp370-tray\" /usr/bin/gsp370-tray /usr/local/bin/gsp370-tray; do [ -x \"$p\" ] && \"$p\" --status && break; done; cfg=\"${XDG_CONFIG_HOME:-$HOME/.config}/gsp370-tray/config\"; [ -r \"$cfg\" ] && grep -E \"^(icon_style|icon_color)=\" \"$cfg\"; true'");
    }
}
