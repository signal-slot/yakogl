#version 100
attribute vec2 v;
varying vec2 p;
void main(){ p = v; gl_Position = vec4(v,0,1); }
