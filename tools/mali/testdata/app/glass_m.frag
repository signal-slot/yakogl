precision mediump float;
varying vec3 v_reflect;
varying vec3 v_refract;
varying float v_fresnel;
uniform samplerCube u_env;
uniform vec3 u_tint;
void main() {
    vec4 a = textureCube(u_env, v_reflect);
    vec4 b = textureCube(u_env, v_refract);
    gl_FragColor = vec4(mix(b.rgb * u_tint, a.rgb, clamp(v_fresnel, 0.0, 1.0)), 1.0);
}
