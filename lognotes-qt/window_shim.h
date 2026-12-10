#pragma once

class QQmlApplicationEngine;

// Qt's own title-bar overlay is not used, so the system-menu entries it greys out and the DWM border
// colour are restored here.

void lognotes_prepare_window(const QQmlApplicationEngine& engine);
void lognotes_set_dark_frame(bool dark);
