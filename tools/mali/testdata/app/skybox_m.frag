precision mediump float;
varying vec3 v_dir;
uniform samplerCube u_sky;
uniform vec3 u_horizon;
void main() {
    vec3 d = normalize(v_dir);
    vec3 c = textureCube(u_sky, d).rgb;
    float h = pow(1.0 - clamp(d.y, 0.0, 1.0), 8.0);
    gl_FragColor = vec4(mix(c, u_horizon, h), 1.0);
}
