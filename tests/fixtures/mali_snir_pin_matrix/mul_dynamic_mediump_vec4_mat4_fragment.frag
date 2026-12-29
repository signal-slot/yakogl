varying mediump vec4 v_coords;
varying mediump mat4 v_mat4;

void main (void)
{
    mediump vec4 res = v_coords * v_mat4;
    gl_FragColor = vec4(res.x, res.y, res.z+res.w, 1.0);
}
