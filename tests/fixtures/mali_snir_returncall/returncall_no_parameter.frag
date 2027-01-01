#version 100
precision highp float;
uniform vec4 frag[14];
uniform sampler2D tex;
varying vec2 p;
#define M mat3(frag[0].xyz, frag[1].xyz, frag[2].xyz)
float f(){ vec2 pt = (M * vec3(p,1.0)).xy; return fract((atan(pt.y,pt.x) - frag[13].x)/6.28); }
void main(){ float d = f(); gl_FragColor = mix(frag[6],frag[7],d); }
