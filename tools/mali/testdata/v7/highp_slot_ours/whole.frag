#version 300 es
precision highp float;
precision highp int;
in mediump vec2 v_v;
in highp vec2 v_w;
layout(location = 0) out highp vec4 o_c;
void main() {
    o_c = vec4(v_v, v_w);
}
