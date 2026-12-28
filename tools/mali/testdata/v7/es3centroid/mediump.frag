#version 300 es
precision mediump float;
layout(location=0) out mediump vec4 o;
centroid in mediump vec4 v;
void main(){ o=v*v.x; }
