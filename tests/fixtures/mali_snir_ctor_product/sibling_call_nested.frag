#version 100
precision highp float;
uniform vec4 frag[14];
uniform sampler2D tex;
varying vec2 p;
#define M mat3(frag[0].xyz, frag[1].xyz, frag[2].xyz)
void main(){ vec2 d = abs(p) - frag[0].xy; gl_FragColor = vec4(min(max(d.x,d.y),0.0) + length(max(d,0.0))); }
