#version 300 es
precision mediump float;
layout(location=0) out mediump vec4 o;
centroid in highp vec4 v;
uniform sampler2D s;
void main(){ o=texture(s,v.xy); }
