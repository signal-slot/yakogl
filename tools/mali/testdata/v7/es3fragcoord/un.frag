#version 300 es
precision mediump float;
precision mediump int;
in highp vec4 v; in mediump vec4 m;
layout(location=0) out mediump vec4 o;
uniform mediump vec4 u; uniform highp vec4 un;
void main(){ o=gl_FragCoord*u+un; }
