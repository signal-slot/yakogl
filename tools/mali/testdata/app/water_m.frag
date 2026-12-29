precision mediump float;
varying vec3 v_world;
varying vec3 v_normal;
uniform sampler2D u_ripples;
uniform samplerCube u_sky;
uniform vec3 u_eye;
uniform vec3 u_deep;
uniform highp float u_time;
void main() {
    vec2 a = texture2D(u_ripples, v_world.xz * 0.1 + vec2(u_time * 0.02, 0.0)).xy;
    vec2 b = texture2D(u_ripples, v_world.xz * 0.17 - vec2(0.0, u_time * 0.03)).xy;
    vec3 n = normalize(v_normal + vec3(a.x + b.x - 1.0, 0.0, a.y + b.y - 1.0) * 0.3);
    vec3 v = normalize(u_eye - v_world);
    float f = 0.02 + 0.98 * pow(1.0 - max(dot(n, v), 0.0), 5.0);
    gl_FragColor = vec4(mix(u_deep, textureCube(u_sky, reflect(-v, n)).rgb, f), 0.6 + 0.4 * f);
}
