#version 300 es
precision mediump float;
layout(location=0) out mediump vec4 o;
centroid in highp vec2 v;
uniform sampler2D s; uniform sampler2D t;
void main(){ o=texture(s,v)*texture(t,v.yx); }
