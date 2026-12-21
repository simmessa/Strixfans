"""Light/dark palettes + stylesheet mirroring the UI mockups."""
from __future__ import annotations

LIGHT = dict(
    bg="#f3f4f6", panel="#ffffff", panel2="#f9fafb", border="#e5e7eb",
    text="#15181e", muted="#6b7280", faint="#9ca3af",
    accent="#5457d6", accent_soft="rgba(84,87,214,0.10)",
    green="#12b76a", amber="#f79009", track="#e5e7eb",
)
DARK = dict(
    bg="#0d0f13", panel="#15181e", panel2="#1a1e26", border="#262b35",
    text="#eceef2", muted="#98a1b0", faint="#5f6875",
    accent="#8b8ef8", accent_soft="rgba(139,142,248,0.14)",
    green="#3ddc85", amber="#fdb022", track="#2a303c",
)


def palette(dark: bool) -> dict:
    return DARK if dark else LIGHT


def qss(dark: bool) -> str:
    c = palette(dark)
    return f"""
* {{
  font-family: "Inter", "Segoe UI", "Cantarell", "Noto Sans", sans-serif;
  color: {c['text']};
  outline: none;
}}
QWidget#Root {{ background: {c['bg']}; }}
QWidget#Header, QWidget#Footer {{
  background: {c['panel']};
}}
QLabel#Title {{ font-size: 15px; font-weight: 700; }}
QLabel#Subtitle, QLabel#Muted {{ color: {c['muted']}; font-size: 12px; }}
QLabel#Faint {{ color: {c['faint']}; font-size: 11px; }}
QLabel#Logo {{
  background: {c['accent']}; color: #ffffff;
  border-radius: 8px; font-size: 14px; font-weight: 800;
}}
QLabel#Badge {{
  border-radius: 9px; padding: 2px 8px;
  font-size: 10px; font-weight: 700;
}}
QLabel#Badge[mode="curve"] {{ color: {c['accent']}; background: {c['accent_soft']}; }}
QLabel#Badge[mode="fixed"] {{ color: {c['amber']}; }}
QLabel#Badge[mode="auto"] {{ color: {c['green']}; }}
QLabel#Step {{
  background: {c['panel2']}; border: 1px solid {c['border']};
  border-radius: 8px; padding: 5px 10px; font-size: 12px;
}}
QLabel#Faint[on="true"] {{ color: {c['accent']}; font-weight: 700; }}
QLabel#CardHead {{
  color: {c['faint']}; font-size: 10px; font-weight: 700;
  letter-spacing: 1px; text-transform: uppercase;
}}
QLabel#Big {{ font-size: 38px; font-weight: 700; }}
QLabel#Unit {{ font-size: 15px; font-weight: 600; color: {c['muted']}; }}
QLabel#H1 {{ font-size: 19px; font-weight: 700; }}
QLabel#RpmBig {{ font-size: 28px; font-weight: 700; }}

QFrame#Card {{
  background: {c['panel']};
  border: 1px solid {c['border']};
  border-radius: 14px;
}}
QFrame#Row {{
  background: transparent;
  border: 1px solid transparent;
  border-radius: 10px;
}}
QFrame#Row:hover {{ background: {c['panel2']}; }}
QFrame#Row[selected="true"] {{
  background: {c['accent_soft']};
  border: 1px solid {c['accent']};
}}
QLabel#Pill {{
  background: {c['panel2']};
  border: 1px solid {c['border']};
  border-radius: 11px;
  padding: 4px 12px;
  font-size: 12px;
  font-weight: 600;
  color: {c['muted']};
}}

QPushButton#Seg {{
  background: transparent; border: 1px solid transparent;
  border-radius: 8px; padding: 6px 10px;
  font-size: 12px; font-weight: 600; color: {c['muted']};
}}
QPushButton#Seg:hover {{ color: {c['text']}; }}
QPushButton#Seg:checked {{
  background: {c['panel2']};
  border: 1px solid {c['border']};
  color: {c['text']};
}}
QFrame#SegWrap {{
  background: {c['panel2']};
  border: 1px solid {c['border']};
  border-radius: 10px;
}}

QPushButton#Icon {{
  background: {c['panel2']};
  border: 1px solid {c['border']};
  border-radius: 9px;
  color: {c['muted']};
}}
QPushButton#Icon:hover {{ color: {c['text']}; }}

QPushButton#Ghost, QPushButton#Primary {{
  border-radius: 9px; padding: 7px 14px;
  font-size: 12px; font-weight: 600;
}}
QPushButton#Ghost {{ background: transparent; border: 1px solid {c['border']}; }}
QPushButton#Ghost:hover {{ background: {c['panel2']}; }}
QPushButton#Primary {{ background: {c['accent']}; border: 1px solid {c['accent']}; color: #ffffff; }}
QPushButton#Primary:hover {{ background: {c['accent']}; }}

QComboBox {{
  background: {c['panel2']}; border: 1px solid {c['border']};
  border-radius: 8px; padding: 4px 8px; font-size: 12px;
}}
QComboBox::drop-down {{ border: none; width: 18px; }}
QComboBox QAbstractItemView {{
  background: {c['panel']}; border: 1px solid {c['border']};
  selection-background-color: {c['accent_soft']};
}}

QSlider#FixedSlider::groove:horizontal {{
  height: 6px; border-radius: 3px; background: {c['track']};
}}
QSlider#FixedSlider::sub-page:horizontal {{
  background: {c['accent']}; border-radius: 3px;
}}
QSlider#FixedSlider::handle:horizontal {{
  background: {c['panel']}; border: 3px solid {c['accent']};
  width: 16px; height: 16px; margin: -8px 0; border-radius: 10px;
}}

QMenu {{ background: {c['panel']}; border: 1px solid {c['border']}; border-radius: 10px; padding: 6px; }}
QMenu::item {{ padding: 6px 18px; border-radius: 7px; font-size: 12.5px; }}
QMenu::item:selected {{ background: {c['accent_soft']}; }}
QToolTip {{
  background: {c['panel']}; color: {c['text']};
  border: 1px solid {c['border']}; border-radius: 6px; padding: 4px 8px;
}}
"""