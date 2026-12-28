#version 300 es
precision mediump float;
layout(location=0) out mediump vec4 o;
centroid in highp vec2 v; in highp vec2 w;
void main(){ o=vec4(v,w); }
