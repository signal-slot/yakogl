#version 100
precision highp float;
uniform vec4 u_c[70];
varying vec2 v_uv;
void main() { gl_FragColor = u_c[0] * v_uv.xyxy + u_c[69]; }
