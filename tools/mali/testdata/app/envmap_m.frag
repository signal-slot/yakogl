precision mediump float;
varying vec3 v_world;
varying vec3 v_normal;
varying vec2 v_uv;
uniform samplerCube u_env;
uniform sampler2D u_albedo;
uniform vec3 u_eye;
uniform float u_reflectivity;
void main() {
    vec3 n = normalize(v_normal);
    vec3 i = normalize(v_world - u_eye);
    vec3 r = reflect(i, n);
    vec3 env = textureCube(u_env, r).rgb;
    vec3 base = texture2D(u_albedo, v_uv).rgb;
    gl_FragColor = vec4(mix(base, env, u_reflectivity), 1.0);
}
