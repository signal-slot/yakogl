precision highp float;
varying highp vec4 v;
uniform highp vec4 h;
vec3 f() {
return (v * h).wzy;
}
void main() {
gl_FragColor = vec4(smoothstep(vec3(-0.5), vec3(1.5), f()), 0.0);
}
