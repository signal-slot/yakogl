#version 300 es
precision mediump float;
precision mediump int;
in highp vec4 v; in mediump vec4 m;
layout(location=0) out mediump vec4 o;
uniform float k;
void main(){ if(gl_FragCoord.y>k) o=v*gl_FragCoord.x; else o=m; }
