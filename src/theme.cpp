#include "theme.h"

namespace strixfans::theme {

const Palette &palette(bool dark) {
    static const Palette lightPal{"#f3f4f6", "#ffffff", "#f9fafb", "#e5e7eb", "#15181e",
                               "#6b7280", "#9ca3af", "#5457d6", "rgba(84,87,214,0.10)",
                               "#12b76a", "#f79009", "#e5e7eb"};
    static const Palette darkPal{"#0d0f13", "#15181e", "#1a1e26", "#262b35", "#eceef2",
                              "#98a1b0", "#5f6875", "#8b8ef8", "rgba(139,142,248,0.14)",
                              "#3ddc85", "#fdb022", "#2a303c"};
    return dark ? darkPal : lightPal;
}

QString qss(bool dark) {
    const Palette &c = palette(dark);
    return QStringLiteral(R"QSS(
* {
  font-family: "Inter", "Segoe UI", "Cantarell", "Noto Sans", sans-serif;
  color: %TEXT%;
  outline: none;
}
QWidget#Root { background: %BG%; }
QWidget#Header, QWidget#Footer { background: %PANEL%; }
QLabel#Title { font-size: 15px; font-weight: 700; }
QLabel#Subtitle, QLabel#Muted { color: %MUTED%; font-size: 12px; }
QLabel#Faint { color: %FAINT%; font-size: 11px; }
QLabel#Faint[on="true"] { color: %ACCENT%; font-weight: 700; }
QLabel#CardHead {
  color: %FAINT%; font-size: 10px; font-weight: 700;
  letter-spacing: 1px;
}
QLabel#Big { font-size: 38px; font-weight: 700; }
QLabel#Unit { font-size: 15px; font-weight: 600; color: %MUTED%; }
QLabel#H1 { font-size: 19px; font-weight: 700; }
QLabel#RpmBig { font-size: 28px; font-weight: 700; }
QLabel#Logo {
  background: %ACCENT%; color: #ffffff;
  border-radius: 8px; font-size: 14px; font-weight: 800;
}
QLabel#Badge { border-radius: 9px; padding: 2px 8px; font-size: 10px; font-weight: 700; }
QLabel#Badge[mode="curve"] { color: %ACCENT%; background: %ACCENTS%; }
QLabel#Badge[mode="fixed"] { color: %AMBER%; }
QLabel#Badge[mode="auto"] { color: %GREEN%; }
QLabel#Step {
  background: %PANEL2%; border: 1px solid %BORDER%;
  border-radius: 8px; padding: 5px 10px; font-size: 12px;
}
QFrame#Card {
  background: %PANEL%;
  border: 1px solid %BORDER%;
  border-radius: 14px;
}
QFrame#Row {
  background: transparent;
  border: 1px solid transparent;
  border-radius: 10px;
}
QFrame#Row:hover { background: %PANEL2%; }
QFrame#Row[selected="true"] {
  background: %ACCENTS%;
  border: 1px solid %ACCENT%;
}
QLabel#Pill {
  background: %PANEL2%;
  border: 1px solid %BORDER%;
  border-radius: 11px;
  padding: 4px 12px;
  font-size: 12px;
  font-weight: 600;
  color: %MUTED%;
}
QPushButton#Seg {
  background: transparent; border: 1px solid transparent;
  border-radius: 8px; padding: 6px 10px;
  font-size: 12px; font-weight: 600; color: %MUTED%;
}
QPushButton#Seg:hover { color: %TEXT%; }
QPushButton#Seg:checked {
  background: %PANEL%;
  border: 1px solid %BORDER%;
  color: %TEXT%;
}
QFrame#SegWrap {
  background: %PANEL2%;
  border: 1px solid %BORDER%;
  border-radius: 10px;
}
QPushButton#Icon {
  background: %PANEL2%;
  border: 1px solid %BORDER%;
  border-radius: 9px;
  color: %MUTED%;
}
QPushButton#Icon:hover { color: %TEXT%; }
QPushButton#Ghost, QPushButton#Primary {
  border-radius: 9px; padding: 7px 14px;
  font-size: 12px; font-weight: 600;
}
QPushButton#Ghost { background: transparent; border: 1px solid %BORDER%; }
QPushButton#Ghost:hover { background: %PANEL2%; }
QPushButton#Primary { background: %ACCENT%; border: 1px solid %ACCENT%; color: #ffffff; }
QComboBox {
  background: %PANEL2%; border: 1px solid %BORDER%;
  border-radius: 8px; padding: 4px 8px; font-size: 12px;
}
QComboBox::drop-down { border: none; width: 18px; }
QComboBox QAbstractItemView {
  background: %PANEL%; border: 1px solid %BORDER%;
  selection-background-color: %ACCENTS%;
}
QSlider#FixedSlider::groove:horizontal {
  height: 6px; border-radius: 3px; background: %TRACK%;
}
QSlider#FixedSlider::sub-page:horizontal { background: %ACCENT%; border-radius: 3px; }
QSlider#FixedSlider::handle:horizontal {
  background: %PANEL%; border: 3px solid %ACCENT%;
  width: 16px; height: 16px; margin: -8px 0; border-radius: 10px;
}
QMenu { background: %PANEL%; border: 1px solid %BORDER%; border-radius: 10px; padding: 6px; }
QMenu::item { padding: 6px 18px; border-radius: 7px; font-size: 12px; }
QMenu::item:selected { background: %ACCENTS%; }
QToolTip {
  background: %PANEL%; color: %TEXT%;
  border: 1px solid %BORDER%; border-radius: 6px; padding: 4px 8px;
}
)QSS")
        .replace("%BG%", c.bg)
        .replace("%PANEL%", c.panel)
        .replace("%PANEL2%", c.panel2)
        .replace("%BORDER%", c.border)
        .replace("%TEXT%", c.text)
        .replace("%MUTED%", c.muted)
        .replace("%FAINT%", c.faint)
        .replace("%ACCENTS%", c.accentSoft)
        .replace("%ACCENT%", c.accent)
        .replace("%GREEN%", c.green)
        .replace("%AMBER%", c.amber)
        .replace("%TRACK%", c.track);
}

}  // namespace strixfans::theme