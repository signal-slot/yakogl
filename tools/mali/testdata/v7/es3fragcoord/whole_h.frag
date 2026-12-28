#version 300 es
precision highp float;
precision highp int;
in highp vec4 v; in mediump vec4 m;
layout(location=0) out highp vec4 o;
void main(){ o=gl_FragCoord; }
