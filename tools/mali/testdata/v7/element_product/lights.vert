// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
// Each light's matrix picked in a loop, and one at an index of the application.
struct Light {
    highp mat4 turn;
    highp vec4 color;
    mediump float power;
};
uniform Light u_light[3];
uniform highp mat4 u_mvp;
uniform int u_first;
attribute highp vec4 a_position;
varying mediump vec4 v_color;
void main() {
    gl_Position = u_mvp * a_position;
    highp vec4 at = u_light[u_first].turn * a_position;
    highp vec4 sum = vec4(0.0);
    for (int i = 0; i < 3; i++) {
        sum += (u_light[i].turn * at) * u_light[i].power + u_light[i].color;
    }
    v_color = sum;
}
