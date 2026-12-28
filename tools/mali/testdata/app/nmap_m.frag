#extension GL_OES_standard_derivatives : require
precision mediump float;
varying vec3 v_p; varying vec3 v_n; varying vec2 v_uv;
uniform sampler2D bumps;
uniform samplerCube sky;
uniform vec3 eye;

/* the surface's frame from how the position moves with the coordinates */
mat3 frame(vec3 n) {
    vec3 px = dFdx(v_p), py = dFdy(v_p);
    vec2 cx = dFdx(v_uv), cy = dFdy(v_uv);
    vec3 along = (px * cy.y - py * cx.y) * sign(cx.x * cy.y - cx.y * cy.x);
    along = normalize(along - n * dot(n, along));
    return mat3(along, cross(n, along), n);
}

void main() {
    mat3 f = frame(normalize(v_n));
    vec3 n = normalize(f * (texture2D(bumps, v_uv).xyz * 2.0 - 1.0));
    gl_FragColor = textureCube(sky, reflect(normalize(v_p - eye), n));
}
