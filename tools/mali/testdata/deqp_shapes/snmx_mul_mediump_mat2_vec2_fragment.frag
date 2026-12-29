varying mediump mat2 v_mat2;
varying mediump vec2 v_coords;

void main (void)
{
    mediump vec2 res = v_mat2 * v_coords;
    gl_FragColor = vec4(res.x, res.y, res.x, 1.0);
}
