#version 300 es
precision highp float; precision highp int;
in highp vec4 v_v; void main() { gl_FragDepth = v_v.x; }
