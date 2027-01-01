#version 100
precision highp float;
uniform vec4 frag[14];
uniform sampler2D tex;
varying vec2 p;
#define M mat3(frag[0].xyz, frag[1].xyz, frag[2].xyz)
void main(){ vec2 sc = abs((M * vec3(p,1.0)).xy) - frag[8].xy; gl_FragColor = vec4(sc * frag[8].zw, 0.0, 1.0); }
