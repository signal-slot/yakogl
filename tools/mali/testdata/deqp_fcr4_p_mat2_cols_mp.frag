varying mediump mat2 v_mat2;

void main (void)
{
    gl_FragColor = vec4(v_mat2[0], v_mat2[1]);
}
