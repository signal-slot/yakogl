varying highp mat3 v_mat3;

void main (void)
{
    gl_FragColor = vec4(v_mat3[0].x, v_mat3[1].y, v_mat3[2].z, 1.0);
}
