varying mediump mat3 v_mat3;
varying mediump float v_coords;

void main (void)
{
    gl_FragColor = vec4(v_mat3[0].x, v_mat3[1].y, v_mat3[2].z, v_coords);
}
