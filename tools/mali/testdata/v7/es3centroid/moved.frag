#version 300 es
precision mediump float;
layout(location=0) out mediump vec4 o;
centroid in highp vec4 v;
uniform highp vec4 k;
void main(){ o=v*k; }
