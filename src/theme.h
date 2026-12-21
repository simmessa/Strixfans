#pragma once
#include <QString>

namespace strixfans::theme {

struct Palette {
    const char *bg, *panel, *panel2, *border, *text, *muted, *faint;
    const char *accent, *accentSoft, *green, *amber, *track;
};

const Palette &palette(bool dark);
QString qss(bool dark);

}  // namespace strixfans::theme