#version 300 es
precision highp float;
precision highp int;
in mediump vec2 v_v;
in highp float v_w;
uniform mediump vec2 u_h;
layout(location = 0) out highp vec4 o_c;
void main() {
    o_c = vec4(v_w, v_v * u_h, 1.0);
}
