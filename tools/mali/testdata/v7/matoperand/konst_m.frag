precision mediump float;
varying vec4 v;
void main() {
    vec3 y = mat3(0.299, 0.587, 0.114, 0.596, -0.274, -0.322, 0.211, -0.523, 0.312) * v.rgb;
    gl_FragColor = vec4(y, v.a);
}
