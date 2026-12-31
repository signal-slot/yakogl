precision highp float;
varying highp vec4 v;
uniform highp vec3 u[3];
uniform int i;
void main() {
    mediump vec3 t = u[i];
    gl_FragColor = vec4(smoothstep(vec3(0.0), vec3(1.0), t), 1.0);
}
