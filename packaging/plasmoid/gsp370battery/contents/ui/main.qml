pragma ComponentBehavior: Bound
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
    readonly property bool showHeadband: root.showCompact && root.linkState === "on" && root.percent >= 0 && root.iconStyle === "headband"
    readonly property string compactText: linkState === "on" && percent >= 0 ? percent + "%" : (hasError ? "!" : "")
    readonly property color headbandInk: root.iconColor === "light" ? "#ffffff" : (root.iconColor === "dark" ? "#1a1a1a" : root.labelColor)
    readonly property color widgetTextColor: root.iconColor === "light" ? "#ffffff" : (root.iconColor === "dark" ? "#1a1a1a" : root.labelColor)
    readonly property int headbandSize: Math.round(Kirigami.Units.iconSizes.smallMedium)
    readonly property int compactLeftPadding: root.showCompact ? Math.max(6, Math.round(Kirigami.Units.smallSpacing * 1.5)) : 0
    readonly property color headbandAccent: {
        if (root.iconColor === "light") {
            return "#ffffff";
        }
        if (root.iconColor === "dark") {
            return "#1a1a1a";
        }
        if (root.percent <= 10) {
            return root.darkPanel ? "#ff5c5c" : "#c82434";
        }
        if (root.percent <= 20) {
            return root.darkPanel ? "#ffb454" : "#bd5400";
        }
        if (root.percent <= 40) {
            return root.darkPanel ? "#faba00" : "#966800";
        }
        return root.darkPanel ? "#5ee08a" : "#128348";
    }

    Plasmoid.title: "GSP 370 Battery"
    Plasmoid.icon: "audio-headset"
    Plasmoid.backgroundHints: PlasmaCore.Types.NoBackground
    Plasmoid.status: showCompact ? PlasmaCore.Types.ActiveStatus : PlasmaCore.Types.PassiveStatus

    toolTipMainText: "GSP 370"
    toolTipSubText: root.stateText()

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
        ctx.fill();
    }

    function paintHeadband(ctx) {
        const size = root.headbandSize;
        const unit = size / 24;
        const fraction = Math.max(0, Math.min(100, root.percent)) / 100;
        ctx.clearRect(0, 0, size, size);
        ctx.save();
        ctx.scale(unit, unit);
        ctx.lineCap = "round";
        ctx.lineWidth = 2.8;
        ctx.globalAlpha = 0.32;
        ctx.strokeStyle = root.headbandInk;
        ctx.beginPath();
        ctx.moveTo(2.5, 14);
        ctx.lineTo(2.5, 12);
        ctx.arc(12, 12, 9.5, Math.PI, 2 * Math.PI);
        ctx.lineTo(21.5, 14);
        ctx.stroke();

        ctx.globalAlpha = 1;
        if (fraction > 0) {
            ctx.strokeStyle = root.headbandAccent;
            ctx.beginPath();
            ctx.moveTo(2.5, 14);
            ctx.lineTo(2.5, 12);
            ctx.arc(12, 12, 9.5, Math.PI, Math.PI * (1 + fraction));
            if (fraction === 1) {
                ctx.lineTo(21.5, 14);
            }
            ctx.stroke();
        }
        ctx.fillStyle = root.headbandInk;
        root.paintCup(ctx, 4.25, 16.75, 3.25, 4.75, 2.5);
        root.paintCup(ctx, 19.75, 16.75, 3.25, 4.75, 2.5);
        ctx.restore();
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
            spacing: root.showHeadband ? Math.max(2, Math.round(Kirigami.Units.smallSpacing / 2)) : 0

            Canvas {
                id: headband
                visible: root.showHeadband
                Layout.preferredWidth: root.headbandSize
                Layout.preferredHeight: root.headbandSize
                antialiasing: true
                onPaint: {
                    const ctx = getContext("2d");
                    root.paintHeadband(ctx);
                }
                Connections {
                    target: root
                    function onPercentChanged() { headband.requestPaint(); }
                    function onHeadbandInkChanged() { headband.requestPaint(); }
                    function onHeadbandAccentChanged() { headband.requestPaint(); }
                }
                onVisibleChanged: if (visible) requestPaint()
                onWidthChanged: requestPaint()
                onHeightChanged: requestPaint()
            }

            PlasmaComponents3.Label {
                id: label
                visible: root.showCompact && !root.showHeadband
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
            // Missing executables and empty output must remain visible.
            let state = "error";
            let style = "digits";
            let color = "color";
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
                    style = ["headband", "headset", "headset-dial", "dial"].includes(text.toLowerCase()) ? "headband" : "digits";
                } else if (key === "icon_color") {
                    const mode = text.toLowerCase();
                    if (["light", "white"].includes(mode)) {
                        color = "light";
                    } else if (["dark", "black"].includes(mode)) {
                        color = "dark";
                    } else if (["color", "colour"].includes(mode)) {
                        color = "color";
                    }
                }
            });
            root.iconStyle = style;
            root.iconColor = color;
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
        onTriggered: {
            batterySource.disconnectSource(root.statusCommand);
            root.linkState = "error";
            root.percent = -1;
            root.busy = false;
        }
    }

    Component.onCompleted: {
        root.refreshTheme();
    }

    function refreshTheme() {
        themeSource.connectSource("kreadconfig6 --file kdeglobals --group Colors:Window --key BackgroundNormal");
    }

    readonly property string statusCommand: "sh -c 'for p in \"$HOME/.local/bin/gsp370-tray\" /usr/bin/gsp370-tray /usr/local/bin/gsp370-tray; do if [ -x \"$p\" ]; then \"$p\" --status; break; fi; done; cfg=\"${XDG_CONFIG_HOME:-$HOME/.config}/gsp370-tray/config\"; [ -r \"$cfg\" ] && grep -E \"^(icon_style|icon_color)=\" \"$cfg\"; true'"

    function refresh() {
        if (root.busy) {
            return;
        }
        root.busy = true;
        batterySource.connectSource(root.statusCommand);
    }
}
